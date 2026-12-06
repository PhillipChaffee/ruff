//! Managers: the keywords of `create()` and `update()`.

use crate::types::callable::CallableTypeKind;
use crate::types::signatures::CallableSignature;
use crate::types::{
    CallableType, ClassBase, KnownClass, Parameter, ParameterKind, Parameters, Signature,
    Specialization, StaticClassLiteral, Type,
};
use crate::{Db, ProgramEnvironment};

use super::model::field_keyword_parameters;
use super::{is_django_file, is_model};

/// The keyword parameters that a manager or queryset method of a model takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ModelKeywords {
    /// The keywords of the model's constructor, which `create()` passes on.
    Constructor,
    /// The fields of the model, whose values `update()` sets in the database.
    Fields,
}

impl ModelKeywords {
    pub(super) fn of_method(name: &str) -> Option<Self> {
        match name {
            "create" | "acreate" => Some(Self::Constructor),
            "update" | "aupdate" => Some(Self::Fields),
            _ => None,
        }
    }
}

/// Give `create()` and `acreate()` of a manager or queryset the keyword parameters of the model's
/// constructor, and `update()` and `aupdate()` the fields of the model, as `keywords` says.
///
/// Django's `QuerySet.create(**kwargs)` calls `self.model(**kwargs)` and saves the result, so
/// `Book.objects.create(title="Dune")` raises the same `TypeError` as `Book(title="Dune")`. The
/// stubs declare `def create(self, **kwargs: Any) -> _T_co`, which accepts any keyword. We replace
/// `**kwargs` with the keyword parameters of the model's `__init__`: the one that we synthesize from
/// the fields, or the one that the model defines.
/// ```py
/// class Book(models.Model):
///     title = models.CharField(max_length=200)
///
/// # Book.objects.create is `(*, title: str | int | Combinable = ..., id: Any = ..., pk: Any = ...) -> Book`
/// ```
///
/// `QuerySet.update(**kwargs)` sets the fields that the keywords name, and raises `FieldDoesNotExist`
/// for another name. We give it a keyword parameter for each field, the same ones as the
/// `__init__` that we synthesize from the fields, even when the model or a base class defines its
/// own `__init__`, because `update()` does not call the constructor. If we cannot see all the
/// fields, for example because a base class is unknown, `update()` keeps its declared signature.
///
/// The other parameters of the declared method, such as `through_defaults` of a many-to-many
/// manager, and its return type are kept. `class` is the class that declares the method, and
/// `specialization` its type arguments, which name the model.
///
/// Returns `None`, which keeps the declared method, for a method that is not Django's own, such as
/// an override in a custom manager, and when the model is not known.
pub(super) fn model_keywords_method<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: StaticClassLiteral<'db>,
    specialization: Option<Specialization<'db>>,
    ty: Type<'db>,
    keywords: ModelKeywords,
) -> Option<Type<'db>> {
    let Type::FunctionLiteral(function) = ty else {
        return None;
    };
    if !is_django_file(db, class.program_file(db)) {
        return None;
    }
    // The type arguments of `BaseManager` or `QuerySet`, whichever `class` inherits from.
    let base_specialization = |known: KnownClass| {
        class
            .iter_mro(db, specialization)
            .filter_map(ClassBase::into_class)
            .filter_map(|base| base.static_class_literal(db))
            .find(|(base, _)| base.is_known(db, known))
            .and_then(|(_, specialization)| specialization)
    };
    let base = if let Some(manager) = base_specialization(KnownClass::DjangoBaseManager) {
        manager
    } else {
        base_specialization(KnownClass::DjangoQuerySet)?
    };
    let model = *base.types(db).first()?;
    let (model_class, model_specialization) =
        model.nominal_class(db, env)?.static_class_literal(db)?;
    if !is_model(db, model_class) {
        return None;
    }
    let [declared] = function.signature(db).overloads.as_slice() else {
        return None;
    };
    let declared_parameters = declared.parameters();
    declared_parameters.keyword_variadic()?;

    // The keyword parameters of each overload of the new method, before we drop those that the
    // declared method already has.
    let keyword_parameters: Vec<Vec<Parameter<'db>>> = match keywords {
        ModelKeywords::Constructor => {
            let Type::BoundMethod(init) = model
                .member(db, env, "__init__")
                .place
                .ignore_possibly_undefined()?
            else {
                return None;
            };
            // `create()` only passes keywords on, so positional parameters of `__init__` become
            // keyword-only, and positional-only and variadic positional parameters are dropped.
            init.bound_signatures(db)?
                .iter()
                .map(|init| {
                    init.parameters()
                        .iter()
                        .filter_map(|parameter| match parameter.kind() {
                            ParameterKind::PositionalOrKeyword { .. } => {
                                Some(parameter.positional_or_keyword_to_keyword_only())
                            }
                            ParameterKind::KeywordOnly { .. }
                            | ParameterKind::KeywordVariadic { .. } => Some(parameter.clone()),
                            ParameterKind::PositionalOnly { .. }
                            | ParameterKind::Variadic { .. } => None,
                        })
                        .collect()
                })
                .collect()
        }
        ModelKeywords::Fields => vec![field_keyword_parameters(
            db,
            env,
            model_class,
            model_specialization,
            ModelKeywords::Fields,
        )?],
    };

    let overloads = keyword_parameters.into_iter().map(|keywords| {
        let keywords = keywords.into_iter().filter(|parameter| {
            parameter
                .keyword_name()
                .is_none_or(|name| declared_parameters.keyword_by_name(name).is_none())
        });
        let parameters = declared_parameters
            .iter()
            .filter(|parameter| !parameter.is_keyword_variadic())
            .cloned()
            .chain(keywords);
        Signature::new_generic(
            declared.generic_context,
            Parameters::standard(parameters),
            declared.return_ty,
        )
        .with_definition(declared.definition)
    });
    Some(Type::Callable(CallableType::new(
        db,
        CallableSignature::from_overloads(overloads),
        CallableTypeKind::FunctionLike,
    )))
}
