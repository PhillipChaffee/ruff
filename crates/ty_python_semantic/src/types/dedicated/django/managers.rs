//! Managers: the model that Django binds a manager to, the methods that a manager copies from its
//! `QuerySet` class, the manager class that `Manager.from_queryset()` creates, and the keywords of
//! `create()` and `update()`.

use ruff_python_ast::name::Name;
use rustc_hash::FxHashSet;
use ty_python_core::place_table;

use crate::types::call::Binding;
use crate::types::callable::CallableTypeKind;
use crate::types::member::class_member;
use crate::types::signatures::CallableSignature;
use crate::types::{
    CallableType, ClassBase, IntersectionType, KnownClass, Parameter, ParameterKind, Parameters,
    Signature, Specialization, StaticClassLiteral, Type,
};
use crate::{Db, ProgramEnvironment};

use super::constructor::field_keyword_parameters;
use super::definitions::is_defined_in_django;

/// The keyword arguments that a call accepts for the fields of a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ModelKeywords {
    /// The keywords of the model's constructor, which `create()` passes on.
    Constructor,
    /// The fields of the model, whose values `update()` sets in the database.
    Fields,
}

impl ModelKeywords {
    /// Returns the keywords that the method `name` of a manager or a `QuerySet` takes, or `None`
    /// for a method whose keywords do not name the model's fields.
    pub(super) fn of_method(name: &str) -> Option<Self> {
        match name {
            "create" | "acreate" => Some(Self::Constructor),
            "update" | "aupdate" => Some(Self::Fields),
            _ => None,
        }
    }
}

/// Returns the method `name` that a manager, specialized with `specialization`, copies from its
/// `QuerySet` class, or `None` if the manager has no such method.
///
/// A manager created with `QuerySet.as_manager()` or `Manager.from_queryset()` has a copy of every
/// public method that the custom `QuerySet` class adds. For example, `Book.objects.published()`
/// calls `BookQuerySet.published`:
/// ```py
/// class BookQuerySet(models.QuerySet["Book"]):
///     def published(self) -> "BookQuerySet": ...
///
/// class Book(models.Model):
///     objects = BookQuerySet.as_manager()
/// ```
///
/// django-stubs gives such a manager the type `Manager[Book, BookQuerySet]`, so we look the method
/// up on the second type argument of `BaseManager`, which `specialization` holds.
pub(super) fn manager_queryset_method<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    specialization: Specialization<'db>,
    name: &str,
) -> Option<Type<'db>> {
    // Django does not copy private methods.
    if name.starts_with('_') {
        return None;
    }
    let queryset_ty = *specialization.types(db).get(1)?;

    // The stubs already declare the methods of `QuerySet` itself on the manager, or leave them
    // out on purpose, so only the classes below `QuerySet` count.
    queryset_ty
        .nominal_class(db, env)?
        .iter_mro(db)
        .filter_map(ClassBase::into_class)
        .map_while(|base| base.static_class_literal(db))
        .take_while(|base| !base.is_known(db, KnownClass::DjangoQuerySet))
        .find(|base| !class_member(db, base.body_scope(db), name).is_undefined())?;

    // Django copies only methods, not other attributes of the class.
    let method = queryset_ty
        .member(db, env, name)
        .place
        .ignore_possibly_undefined()?;
    matches!(method, Type::BoundMethod(_)).then_some(method)
}

/// Returns the manager class that a call to `Manager.from_queryset()` creates, where `manager` is
/// the class that the method is called on, and `binding` the call's arguments.
///
/// django-stubs declares the return type as `type[Self]`, which loses the `QuerySet` class. We
/// specialize the manager with the model and the `QuerySet` class instead, so that the manager
/// has the methods of the custom `QuerySet`:
/// ```py
/// class BookQuerySet(models.QuerySet["Book"]): ...
///
/// # BookManager is Manager[Book, BookQuerySet]
/// BookManager = models.Manager.from_queryset(BookQuerySet)
/// ```
///
/// Returns `None`, which keeps the declared return type, if `manager` is not a generic manager
/// class with two type parameters, or if the argument is not a `QuerySet` class. We take the two
/// type parameters to be the model and the `QuerySet` class, in that order, as `BaseManager`
/// declares them.
pub(in crate::types) fn from_queryset_return_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    manager: Type<'db>,
    binding: &Binding<'db>,
) -> Option<Type<'db>> {
    let manager = manager.to_class_type(db)?.static_class_literal(db)?;
    // A manager class that fixes its own type arguments cannot be specialized again.
    if manager.generic_context(db)?.len(db) != 2
        || !manager
            .iter_mro(db, None)
            .filter_map(ClassBase::into_class)
            .any(|base| base.is_known(db, KnownClass::DjangoBaseManager))
    {
        return None;
    }

    let queryset = binding
        .parameter_type_by_name(db, "queryset_class", false)
        .ok()??
        .to_instance_approximation(db, env)?;
    let model = queryset
        .nominal_class(db, env)?
        .iter_mro(db)
        .filter_map(ClassBase::into_class)
        .find(|base| base.is_known(db, KnownClass::DjangoQuerySet))
        .and_then(|base| base.specialization(db)?.types(db).first().copied())?;

    Some(Type::from(
        manager.apply_specialization(db, |generic_context| {
            generic_context.specialize(db, vec![model, queryset])
        }),
    ))
}

/// Returns the manager `ty`, which the class body of the model `model` declares or inherits, bound
/// to `model`, or `None` if `ty` is not a manager.
///
/// Nothing in `models.Manager()` names the model, so the call creates a
/// `Manager[Model, QuerySet[Model, Model]]`, and a subclass that does not name the model, such as
/// `class BookManager(models.Manager)`, leaves the model unknown. Django binds every manager to the
/// model that declares or inherits it, as if it were written `models.Manager["Book"]()`:
/// ```py
/// class Book(models.Model):
///     objects = models.Manager()  # Manager[Book, QuerySet[Book, Book]]
///     published = BookManager()  # BookManager, with the methods of Manager[Book, QuerySet[Book, Book]]
/// ```
///
/// The manager keeps a `QuerySet` class that it names, such as the `BookQuerySet` of
/// `BookQuerySet.as_manager()`. A manager class that already names `model` stays as it is. One that
/// names another model, such as the `AuthorManager(models.Manager["Author"])` that a multi-table
/// child `Writer(Author)` inherits, becomes `AuthorManager & Manager[Writer, ...]`, so that
/// `Writer.objects.get()` is a `Writer`, as Django returns.
///
/// We take the first type parameter of the most derived generic manager class to be the model, as
/// it is for `BaseManager` and `Manager`.
///
/// `ty` is the type of the manager according to the stubs. `model` must be a model.
pub(super) fn bound_manager<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    model: StaticClassLiteral<'db>,
    ty: Type<'db>,
) -> Option<Type<'db>> {
    let manager = ty.nominal_class(db, env)?;

    // The most derived generic manager class, which is `Manager` itself for `models.Manager()`, and
    // the type arguments that the manager gives it.
    let (generic_manager, declared) = manager
        .iter_mro(db)
        .filter_map(ClassBase::into_class)
        .filter_map(|base| base.static_class_literal_and_specialization(db))
        .find(|(base, _)| {
            base.generic_context(db).is_some()
                && base
                    .iter_mro(db, None)
                    .filter_map(ClassBase::into_class)
                    .any(|base| base.is_known(db, KnownClass::DjangoBaseManager))
        })?;
    let declared = declared?.types(db);
    let generic_context = generic_manager.generic_context(db)?;

    // The first type argument is the model. A type argument that the stubs derive from the model,
    // such as the `QuerySet[Model, Model]` of `models.Manager()`, is derived from `model` instead.
    // Any other is kept, such as the `QuerySet` class of `BookQuerySet.as_manager()` for a
    // `BookQuerySet` that does not name its model.
    let derived = generic_context.specialize_partial(
        db,
        declared
            .iter()
            .enumerate()
            .map(|(index, ty)| (index == 0).then_some(*ty)),
    );
    let model_instance = Type::instance(db, env, model.default_specialization(db));
    let types: Vec<_> = declared
        .iter()
        .zip(derived.types(db))
        .enumerate()
        .map(|(index, (declared, derived))| {
            if index == 0 {
                Some(model_instance)
            } else {
                (declared != derived).then_some(*declared)
            }
        })
        .collect();
    let bound = Type::instance(
        db,
        env,
        generic_manager.apply_specialization(db, |generic_context| {
            generic_context.specialize_partial(db, types)
        }),
    );

    if manager.static_class_literal(db) == Some(generic_manager) {
        Some(bound)
    } else {
        // A subclass keeps its own methods, and gets the model from the generic manager.
        Some(IntersectionType::from_two_elements(db, env, ty, bound))
    }
}

/// A manager that a model inherits from a base class, bound to the model (see
/// [`inherited_managers`]).
#[derive(Debug, Clone, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
struct InheritedManager<'db> {
    name: Name,
    ty: Type<'db>,
}

/// Returns the managers that the model `model` inherits from its base classes, each bound to
/// `model`.
///
/// Django gives each model its own copy of the managers that its base classes declare, bound to the
/// model:
/// ```py
/// class Publication(models.Model):
///     objects = models.Manager()
///
///     class Meta:
///         abstract = True
///
/// class Magazine(Publication): ...
///
/// # Magazine.objects is a Manager[Magazine, QuerySet[Magazine, Magazine]].
/// ```
///
/// For each name, the first base class in the MRO that declares it decides, whether or not it is a
/// manager. A manager that one of Django's own classes declares is left out, because django-stubs
/// already binds it to each subclass: `AbstractUser` declares `objects: ClassVar[UserManager[Self]]`.
///
/// `model` must be a model.
#[salsa::tracked(
    returns(deref),
    cycle_initial=|_, _, _, _| Box::default(),
    heap_size=ruff_memory_usage::heap_size,
)]
fn inherited_managers<'db>(
    db: &'db dyn Db,
    model: StaticClassLiteral<'db>,
) -> Box<[InheritedManager<'db>]> {
    let env = ProgramEnvironment::from_scope(model.body_scope(db));
    let mut declared = FxHashSet::default();
    let mut managers = Vec::new();
    let bases = model
        .iter_mro(db, None)
        .skip(1)
        .filter_map(ClassBase::into_class)
        .filter_map(|base| base.static_class_literal(db));
    for base in bases {
        let scope = base.body_scope(db);
        let is_django = is_defined_in_django(db, base);
        for symbol in place_table(db, scope).symbols() {
            let name = symbol.name();
            let Some(ty) = class_member(db, scope, name).ignore_possibly_undefined() else {
                continue;
            };
            if !declared.insert(name.clone()) || is_django {
                continue;
            }
            if let Some(ty) = bound_manager(db, &env, model, ty) {
                managers.push(InheritedManager {
                    name: name.clone(),
                    ty,
                });
            }
        }
    }
    managers.into_boxed_slice()
}

/// Returns the manager `name` that the model `model` inherits from a base class, bound to `model`
/// (see [`inherited_managers`]), or `None` if the model inherits no such manager.
///
/// `model` must be a model.
pub(super) fn inherited_manager<'db>(
    db: &'db dyn Db,
    model: StaticClassLiteral<'db>,
    name: &str,
) -> Option<Type<'db>> {
    inherited_managers(db, model)
        .iter()
        .find(|manager| manager.name == name)
        .map(|manager| manager.ty)
}

/// Returns whether the member `name` that [`synthesized_member`](super::synthesized_member) gives
/// `class` is a copy that Django makes of a member that another class declares: a method that a
/// manager copies from its `QuerySet` class (see [`manager_queryset_method`]), or a manager that a
/// model inherits from a base class (see [`inherited_manager`]).
///
/// A class that declares such a name overrides the declaration that Django copies, not the copy, so
/// the override checks skip the copy. A method that a manager class defines is not checked against
/// the `QuerySet` method of that name: `from_queryset()` does not copy a method that the class it
/// is called on already has (it skips each name for which `hasattr(cls, name)` holds), and the copy
/// that a subclass of the class it creates overrides is a wrapper that takes any arguments. Here,
/// `Magazine.objects` overrides `Publication.objects`, and a `ClassVar` may override it:
/// ```py
/// class Publication(models.Model):
///     objects = models.Manager()
///
///     class Meta:
///         abstract = True
///
/// class Periodical(Publication): ...
///
/// class Magazine(Periodical):
///     objects: ClassVar[models.Manager["Magazine"]] = models.Manager()
/// ```
pub(in crate::types) fn is_copied_member<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
    name: &str,
) -> bool {
    // `synthesized_member` gives `BaseManager` only the methods that it copies.
    class.is_known(db, KnownClass::DjangoBaseManager)
        || (class.is_django_model(db) && inherited_manager(db, class, name).is_some())
}

/// Returns Django's method `ty` of a manager or a `QuerySet`, `create()`, `acreate()`, `update()`
/// or `aupdate()`, with the keyword parameters that `keywords` names for the model, or `None` to
/// keep the declared method.
///
/// `class` is the class that declares the method, and `specialization` its type arguments, which
/// name the model.
///
/// Django's `QuerySet.create(**kwargs)` calls `self.model(**kwargs)` and saves the result, so
/// `Book.objects.create(title="Dune")` raises the same `TypeError` as `Book(title="Dune")`. The
/// stubs declare `def create(self, **kwargs: Any) -> _T_co`, which accepts any keyword. For
/// [`ModelKeywords::Constructor`], we replace `**kwargs` with the parameters of the model's
/// `__init__` that a keyword argument can fill: the one that we synthesize from the fields, or the
/// one that the model defines or inherits.
/// ```py
/// class Book(models.Model):
///     title = models.CharField(max_length=200)
///
/// # Book.objects.create is `(*, title: str | int | Combinable = ..., id: ... = ..., pk: ... = ...) -> Book`
/// ```
///
/// `QuerySet.update(**kwargs)` sets the fields that the keywords name, and raises
/// `FieldDoesNotExist` for another name. For [`ModelKeywords::Fields`], we replace `**kwargs` with
/// the keyword parameters of [`field_keyword_parameters`], even when the model or a base class
/// defines its own `__init__`, because `update()` does not call the constructor. Where that
/// function cannot list every keyword, for example because a base class is unknown, `update()`
/// keeps its declared signature.
///
/// The other parameters of the declared method, such as `through_defaults` of a many-to-many
/// manager, and its return type are kept. A field with the name of such a parameter is left out,
/// because Django passes that keyword to the declared parameter.
///
/// Returns `None` for a method that a project's class defines, such as a `create()` that a custom
/// `QuerySet` class overrides, and when the model is not known.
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
    if !is_defined_in_django(db, class) {
        return None;
    }
    // The type arguments of `BaseManager` or `QuerySet`, whichever `class` inherits from.
    let base_specialization = |known: KnownClass| {
        class
            .iter_mro(db, specialization)
            .filter_map(ClassBase::into_class)
            .find(|base| base.is_known(db, known))
            .and_then(|base| base.specialization(db))
    };
    let base = if let Some(manager) = base_specialization(KnownClass::DjangoBaseManager) {
        // A manager created with `as_manager()` or `from_queryset()` has a copy of a `create()`
        // that the custom `QuerySet` class defines, which replaces the one declared on `Manager`.
        if let Some(method) = manager_queryset_method(db, env, manager, function.name(db).as_str())
        {
            return Some(method);
        }
        manager
    } else {
        base_specialization(KnownClass::DjangoQuerySet)?
    };
    let model = *base.types(db).first()?;
    let (model_class, model_specialization) = model
        .nominal_class(db, env)?
        .static_class_literal_and_specialization(db)?;
    if !model_class.is_django_model(db) {
        return None;
    }

    // The keyword parameters of each overload of the new method.
    let keyword_parameters: Vec<Box<[Parameter<'db>]>> = match keywords {
        ModelKeywords::Constructor => {
            let Type::BoundMethod(init) = model
                .member(db, env, "__init__")
                .place
                .ignore_possibly_undefined()?
            else {
                return None;
            };
            // `create()` passes only keywords, so a parameter that can take a positional argument
            // becomes keyword-only, and positional-only and variadic positional parameters are
            // left out.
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

    let [declared] = function.signature(db).overloads.as_slice() else {
        return None;
    };
    let declared_parameters = declared.parameters();
    let overloads = keyword_parameters.into_iter().map(|keywords| {
        // A keyword that the declared method takes binds to the declared parameter, such as the
        // `through_defaults` of the `create()` of a many-to-many manager, so we leave out a field
        // of that name.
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
