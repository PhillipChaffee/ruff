//! The rows of `values_list()`, and the attributes that `annotate()`, `prefetch_related()` and
//! django-stubs-ext's `WithAnnotations` add to model instances.

use ruff_python_ast::{self as ast, name::Name};
use ty_module_resolver::KnownModule;

use crate::place::known_module_symbol;
use crate::types::call::{Argument, Binding, Bindings, CallArguments};
use crate::types::callable::CallableTypeKind;
use crate::types::class::{
    ClassLiteral, DynamicNamedTupleAnchor, DynamicNamedTupleLiteral, NamedTupleField,
    NamedTupleSpec,
};
use crate::types::context::InferContext;
use crate::types::diagnostic::INVALID_ARGUMENT_TYPE;
use crate::types::member::class_member;
use crate::types::signatures::CallableSignature;
use crate::types::type_alias::TypeAliasType;
use crate::types::{
    BoundMethodType, CallableType, ClassBase, ClassType, IntersectionType, KnownClass, Parameters,
    Signature, Specialization, StaticClassLiteral, Type, UnionType,
};
use crate::{Db, ProgramEnvironment};

use super::definitions::{is_defined_in_django, is_module};
use super::is_field_type;
use super::lookups::{LOOKUP_SEP, ModelNameKind, resolve_path};

/// Returns the type of the instance that a call to the constructor of a Django aggregate such as
/// `Count` creates, with the name that `annotate()` gives the aggregate when it is passed as a
/// positional argument.
///
/// Django names such an annotation after the field of the aggregate and the lowercase name of its
/// function, in the `default_alias` property of the aggregate:
/// ```py
/// Review.objects.annotate(Count("article"))  # each review has an `article__count` attribute
/// ```
///
/// `annotate()` only sees the types of its arguments, so we record the name in the type of the
/// aggregate: `instance`, the instance that the constructor creates according to the stubs, is
/// intersected with a protocol whose `default_alias` is the name as a string literal. Django only
/// has a name for an aggregate of a single field, without a `filter` or `order_by`, which count as
/// further expressions. The function of an aggregate is given by [`aggregate_function`].
pub(in crate::types) fn constructed_instance_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    instance: Type<'db>,
    arguments: &CallArguments<'_, 'db>,
) -> Option<Type<'db>> {
    let mut field = None;
    let mut expressions = 0;
    for argument in arguments.iter() {
        match argument.kind() {
            Argument::Positional => {
                expressions += 1;
                field = field.or(argument.source_type());
            }
            Argument::Keyword(name) if !matches!(name, "filter" | "order_by") => {}
            _ => return None,
        }
    }
    if expressions != 1 {
        return None;
    }
    let field = field?.as_string_literal()?.value(db);

    let class = instance
        .as_nominal_instance()?
        .class(db, env)
        .static_class_literal(db)?;
    let function = aggregate_function(db, class)?;

    let alias = format!("{field}__{function}");
    Some(IntersectionType::from_two_elements(
        db,
        env,
        instance,
        Type::protocol_with_readonly_members(
            db,
            env,
            [("default_alias", Type::string_literal(db, alias.as_str()))],
        ),
    ))
}

/// Returns the lowercase name of the function of the aggregate class `class`, such as `count` for
/// `Count` and its subclasses, or `None` if `class` is not an aggregate with a function.
///
/// The function of an aggregate is the class in `django.db.models.aggregates` that it is or that
/// it inherits from. The base classes there, `Aggregate` and `BitAggregate`, have no function, so
/// an aggregate that extends one of them directly gets no name here, although Django names it
/// after its own `name` attribute. `StringAgg` always has a second expression, its delimiter, so
/// Django never names it.
///
/// The result is cached, because [`constructed_instance_type`] asks for it on every constructor
/// call with a single string argument, such as `ValueError("message")`, also without Django.
#[salsa::tracked(
    returns(as_ref),
    cycle_initial=|_, _, _, _| None,
    heap_size=ruff_memory_usage::heap_size,
)]
fn aggregate_function<'db>(db: &'db dyn Db, class: StaticClassLiteral<'db>) -> Option<Name> {
    let function = class
        .iter_mro(db, None)
        .filter_map(ClassBase::into_class)
        .filter_map(|base| base.static_class_literal(db))
        .find(|base| {
            is_module(
                db,
                base.program_file(db),
                KnownModule::DjangoDbModelsAggregates,
            )
        })?
        .name(db);
    if matches!(
        function.as_str(),
        "Aggregate" | "BitAggregate" | "StringAgg"
    ) {
        return None;
    }
    Some(Name::new(function.to_lowercase()))
}

/// Returns the type of a call to a method of a Django manager or queryset whose result depends on
/// its arguments in a way that the stubs cannot express: `annotate()`, `prefetch_related()` and
/// `values_list()`. `binding` is the matched overload of the call.
///
/// Returns `None`, which keeps the declared type, for other methods, and when the method that runs
/// is not Django's (see [`is_django_method`]): a method of the same name on a class that is not a
/// Django manager or queryset, or an override in a `QuerySet` or manager class of the project.
pub(in crate::types) fn method_return_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    bound_method: BoundMethodType<'db>,
    binding: &Binding<'db>,
    arguments: &CallArguments<'_, 'db>,
) -> Option<Type<'db>> {
    let name = bound_method.function(db)?.name(db);
    // Check the name first, which is cheaper than finding the class that declares the method.
    let return_type = match name.as_str() {
        "annotate" => annotate_return_type,
        "prefetch_related" => prefetch_related_return_type,
        "values_list" => values_list_return_type,
        _ => return None,
    };
    let receiver = bound_method.self_instance(db);
    if !is_django_method(db, env, receiver, name) {
        return None;
    }
    return_type(db, env, receiver, binding, arguments)
}

/// Returns Django's method `ty` of `QuerySet` that combines two `QuerySet`s, `__and__`, `__or__`
/// or `__xor__`, taking any `QuerySet` of the same model, or `None` to keep the declared method.
///
/// `class` is the class that declares the method, and `specialization` its type arguments, which
/// name the model.
///
/// Django combines two `QuerySet`s of the same model, whatever their annotations, and raises a
/// `TypeError` for `QuerySet`s of different models. The stubs declare
/// `def __or__(self, other: QuerySet[_Model_co, _Row_co]) -> Self`, which rejects a `QuerySet` with
/// annotations that the receiver does not have (see [`annotate_return_type`]):
/// ```py
/// counted = Supplier.objects.annotate(n=Count("id"))
/// counted | Supplier.objects.all()
/// ```
///
/// We give `other` the type `QuerySet[Supplier, Any]` instead. The method keeps its return type,
/// `Self`, because Django's `Query.combine()` merges the other query into a copy of the receiver's,
/// which keeps the receiver's annotations and drops those of the other query.
pub(super) fn combining_operator_method<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: StaticClassLiteral<'db>,
    specialization: Option<Specialization<'db>>,
    ty: Type<'db>,
) -> Option<Type<'db>> {
    let Type::FunctionLiteral(function) = ty else {
        return None;
    };
    if !class.is_known(db, KnownClass::DjangoQuerySet) {
        return None;
    }
    let model = model_class(db, env, *specialization?.types(db).first()?)?;
    let other = Type::instance(
        db,
        env,
        KnownClass::DjangoQuerySet
            .try_to_class_literal(db, env)?
            .apply_specialization(db, |generic_context| {
                generic_context.specialize(
                    db,
                    vec![
                        Type::instance(db, env, model.default_specialization(db)),
                        Type::any(),
                    ],
                )
            }),
    );
    let [declared] = function.signature(db).overloads.as_slice() else {
        return None;
    };
    let parameters = declared.parameters().iter().map(|parameter| {
        if parameter.name().is_some_and(|name| name == "other") {
            parameter.clone().with_annotated_type(other)
        } else {
            parameter.clone()
        }
    });
    let signature = Signature::new_generic(
        declared.generic_context,
        Parameters::standard(parameters),
        declared.return_ty,
    )
    .with_definition(declared.definition);
    Some(Type::Callable(CallableType::new(
        db,
        CallableSignature::single(signature),
        CallableTypeKind::FunctionLike,
    )))
}

/// Returns the type of a call to `annotate()`, which adds the attributes that it creates to the
/// model of the `QuerySet` that it returns.
///
/// `annotate()` sets an attribute on each instance for every keyword argument, and for every
/// aggregate passed as a positional argument (see [`constructed_instance_type`]):
/// ```py
/// article = Article.objects.annotate(title_length=Length("title")).get()
/// article.title_length
///
/// review = Review.objects.annotate(Count("article")).get()
/// review.article__count
/// ```
///
/// After `values_list()`, Django adds a column for every annotation to each row instead.
///
/// The attributes and columns have the type `Any`, because we do not infer the type of an
/// expression's result.
fn annotate_return_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    receiver: Type<'db>,
    binding: &Binding<'db>,
    arguments: &CallArguments<'_, 'db>,
) -> Option<Type<'db>> {
    let keywords = arguments
        .iter()
        .filter_map(|argument| match argument.kind() {
            Argument::Keyword(name) => Some(name),
            _ => None,
        });
    // The matched arguments include the bound `self` argument.
    let arguments_with_self = arguments.with_self(Some(receiver));
    let aggregates = binding
        .signature
        .parameters()
        .variadic()
        .into_iter()
        .flat_map(|(expressions, _)| {
            binding.arguments_for_parameter(&arguments_with_self, expressions)
        })
        .filter_map(|(_, ty)| {
            let alias = ty
                .member(db, env, "default_alias")
                .place
                .ignore_possibly_undefined()?;
            Some(alias.as_string_literal()?.value(db))
        });
    let names: Vec<_> = keywords.chain(aggregates).collect();
    annotated_queryset(
        db,
        env,
        binding.return_ty,
        names.iter().map(|name| (*name, Type::any())),
        |row| row_with_columns(db, env, row, &names),
    )
}

/// Adds `attributes` to the instances of the `QuerySet` type `declared`.
///
/// `declared` is the type that a `QuerySet` method returns according to the stubs, such as
/// `QuerySet[Article, Article]`. We return a `QuerySet` whose model is annotated with the
/// attributes (see [`annotated_model`]). Rows that are instances of the model are annotated too.
/// `other_row` returns the type of any other row, or `None` to keep it.
///
/// For a custom `QuerySet` class, we return the intersection of the class with the annotated
/// `QuerySet`, which keeps the methods of the class:
/// ```py
/// class ArticleQuerySet(models.QuerySet["Article"]):
///     def published(self) -> "ArticleQuerySet": ...
///
/// # `ArticleQuerySet & QuerySet[Article & <title_length>, Article & <title_length>]`
/// Article.objects.annotate(title_length=Length("title"))
/// ```
///
/// Returns `None`, which keeps the declared type, when there are no attributes.
fn annotated_queryset<'db, 'a>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    declared: Type<'db>,
    attributes: impl IntoIterator<Item = (&'a str, Type<'db>)>,
    other_row: impl FnOnce(Type<'db>) -> Option<Type<'db>>,
) -> Option<Type<'db>> {
    let class = declared.nominal_class(db, env)?;
    let &[model, row] =
        base_specialization(db, env, declared, KnownClass::DjangoQuerySet)?.types(db)
    else {
        return None;
    };
    let annotated = annotated_model(db, env, model, attributes)?;
    let row = if row == model {
        annotated
    } else {
        other_row(row).unwrap_or(row)
    };

    let queryset = Type::instance(
        db,
        env,
        KnownClass::DjangoQuerySet
            .try_to_class_literal(db, env)?
            .apply_specialization(db, |generic_context| {
                generic_context.specialize(db, vec![annotated, row])
            }),
    );
    if class.is_known(db, KnownClass::DjangoQuerySet) {
        Some(queryset)
    } else {
        Some(IntersectionType::from_two_elements(
            db, env, declared, queryset,
        ))
    }
}

/// Returns the row `row` of a `values_list()` query with a column of type `Any` for each of the
/// annotations `names` at its end, as Django adds them, or `None` if `row` is not a tuple with a
/// known number of columns or a named row of `values_list(..., named=True)`.
///
/// A named row gets a field for each annotation. Django names the fields of the row only after the
/// fields of `values_list()`, so it has no attribute for an annotation, but we cannot express a
/// named tuple with unnamed fields.
fn row_with_columns<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    row: Type<'db>,
    names: &[&str],
) -> Option<Type<'db>> {
    if let ClassLiteral::DynamicNamedTuple(named_row) =
        row.as_nominal_instance()?.class(db, env).class_literal(db)
        && let DynamicNamedTupleAnchor::Implicit { owner, spec } = named_row.anchor(db)
    {
        let columns = spec
            .fields(db)
            .iter()
            .map(|field| (field.name.clone(), field.ty))
            .chain(names.iter().map(|name| (Name::new(name), Type::any())));
        return Some(named_row_type(db, env, *owner, columns));
    }
    let spec = row.exact_tuple_instance_spec(db)?;
    let columns = spec.as_fixed_length()?.all_elements();
    Some(Type::heterogeneous_tuple(
        db,
        env,
        columns
            .iter()
            .copied()
            .chain(names.iter().map(|_| Type::any())),
    ))
}

/// Returns the type of a call to `prefetch_related()`, which adds the attributes that it creates
/// for the `Prefetch` objects with a `to_attr` to the model of the `QuerySet` that it returns.
///
/// Django stores the related objects of a many-to-many field in a list on each instance, and the
/// related object of a foreign key or one-to-one field as it is, or `None` if there is none
/// (`prefetch_one_level()` in `django/db/models/query.py`):
/// ```py
/// book = Book.objects.prefetch_related(Prefetch("tags", to_attr="tag_list")).get()
/// book.tag_list  # list[Tag]
///
/// book = Book.objects.prefetch_related(Prefetch("author", to_attr="writer")).get()
/// book.writer  # Author
/// ```
///
/// The related model is the model of the `queryset` of the `Prefetch` object, or else the model
/// that the lookup names. We do not add an attribute for a lookup that spans a relation, such as
/// `"author__books"`, because Django sets it on the related objects.
fn prefetch_related_return_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    receiver: Type<'db>,
    binding: &Binding<'db>,
    arguments: &CallArguments<'_, 'db>,
) -> Option<Type<'db>> {
    let declared = binding.return_ty;
    let model = *base_specialization(db, env, declared, KnownClass::DjangoQuerySet)?
        .types(db)
        .first()?;
    let prefetch = known_module_symbol(db, env, KnownModule::DjangoDbModelsQuery, "Prefetch")
        .place
        .ignore_possibly_undefined()?
        .as_class_literal()?
        .as_static()?;

    // The matched arguments include the bound `self` argument.
    let arguments_with_self = arguments.with_self(Some(receiver));
    let (lookups, _) = binding.signature.parameters().variadic()?;
    let attributes: Vec<_> = binding
        .arguments_for_parameter(&arguments_with_self, lookups)
        .filter_map(|(_, ty)| {
            let &[lookup, queryset, to_attr] = ty.specialization_of(db, env, prefetch)?.types(db)
            else {
                return None;
            };
            let to_attr = to_attr.as_string_literal()?.value(db);
            let lookup = lookup.as_string_literal()?.value(db);
            if lookup.contains(LOOKUP_SEP) {
                return None;
            }
            // Without a `queryset`, its type is the default `QuerySet[Model]`.
            let queryset_model = base_specialization(db, env, queryset, KnownClass::DjangoQuerySet)
                .and_then(|specialization| specialization.types(db).first().copied())
                .filter(|related| {
                    !related
                        .nominal_class(db, env)
                        .is_some_and(|class| class.is_known(db, KnownClass::DjangoModel))
                });
            let attribute = match prefetched_relation(db, env, model, lookup) {
                Some(PrefetchedRelation::Many(related)) => KnownClass::List
                    .to_specialized_instance(db, env, &[queryset_model.unwrap_or(related)]),
                // The model of a `queryset` takes precedence over the model of the relation,
                // because Django accepts a queryset of a proxy or child model of the related
                // model. A `queryset` can also leave out the related object.
                Some(PrefetchedRelation::Single(related)) => match queryset_model {
                    Some(queryset_related) => {
                        UnionType::from_two_elements(db, env, queryset_related, Type::none(db, env))
                    }
                    None => related,
                },
                // We do not know whether Django stores a list or a single object, for example for
                // a relation from another model, which we do not see.
                None => Type::any(),
            };
            Some((to_attr, attribute))
        })
        .collect();
    // `prefetch_related()` does not change rows of `values_list()`, which have no instances.
    annotated_queryset(db, env, declared, attributes, |_| None)
}

/// What a relation of a model that `prefetch_related()` follows leads to.
enum PrefetchedRelation<'db> {
    /// Any number of objects of the model, through a many-to-many field.
    Many(Type<'db>),
    /// At most one object, through a foreign key or a one-to-one field, with the type of the
    /// field's attribute, which is `None` only if the field allows NULL.
    Single(Type<'db>),
}

/// Returns what the relation field `lookup` of the model instance type `model` leads to, or `None`
/// if `lookup` does not name a relation field of the model.
fn prefetched_relation<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    model: Type<'db>,
    lookup: &str,
) -> Option<PrefetchedRelation<'db>> {
    let ModelNameKind::ForwardRelation {
        related, is_many, ..
    } = resolve_path(db, model_class(db, env, model)?, lookup).target()?
    else {
        return None;
    };
    if is_many {
        Some(PrefetchedRelation::Many(Type::instance(
            db,
            env,
            related?.default_specialization(db),
        )))
    } else {
        let related = model
            .member(db, env, lookup)
            .place
            .ignore_possibly_undefined()?;
        Some(PrefetchedRelation::Single(related))
    }
}

/// Returns the type arguments of the class `known` in the MRO of the class of the instance type
/// `ty`, such as the model and row types of a custom `QuerySet` class.
fn base_specialization<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    ty: Type<'db>,
    known: KnownClass,
) -> Option<Specialization<'db>> {
    ty.nominal_class(db, env)?
        .iter_mro(db)
        .filter_map(ClassBase::into_class)
        .find(|base| base.is_known(db, known))?
        .specialization(db)
}

/// Returns the value of `WithAnnotations[Article, TitleLength]` from django-stubs-ext, the model
/// `Article` with the items of the `TypedDict` `TitleLength` as attributes:
/// ```py
/// class TitleLength(TypedDict):
///     title_length: int
///
/// def _(article: WithAnnotations[Article, TitleLength]):
///     article.title_length  # int
/// ```
///
/// django-stubs-ext declares the alias as `Annotated[_T, Annotations[_Annotations_co]]`, whose
/// value is the model alone, because the metadata of `Annotated` is not part of the type. We give
/// it the same type as a model that `annotate()` adds the attributes to.
///
/// Returns `None`, which keeps the value of the alias, for other aliases and for an alias that is
/// not specialized with a model and a `TypedDict`.
pub(in crate::types) fn type_alias_value_override<'db>(
    db: &'db dyn Db,
    alias: TypeAliasType<'db>,
) -> Option<Type<'db>> {
    // Check the name first to avoid a module-resolution query for every type alias.
    if alias.name(db) != "WithAnnotations" {
        return None;
    }
    let definition = alias.definition(db);
    if !is_module(
        db,
        definition.program_file(db),
        KnownModule::DjangoStubsExtAnnotations,
    ) {
        return None;
    }
    let &[model, Type::TypedDict(annotations)] = alias.specialization(db)?.types(db) else {
        return None;
    };
    let env = ProgramEnvironment::from_definition(definition);
    annotated_model(
        db,
        &env,
        model,
        annotations
            .items(db)
            .iter()
            .map(|(name, field)| (name.as_str(), field.declared_ty)),
    )
}

/// Adds `attributes` to the model instance type `model`, as the intersection of the model with a
/// protocol that has one member per attribute. Django sets a plain attribute on each instance, so
/// the members also accept writes of their type.
///
/// Returns `None` when there are no attributes.
fn annotated_model<'db, 'a>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    model: Type<'db>,
    attributes: impl IntoIterator<Item = (&'a str, Type<'db>)>,
) -> Option<Type<'db>> {
    let mut attributes = attributes.into_iter().peekable();
    attributes.peek()?;
    Some(IntersectionType::from_two_elements(
        db,
        env,
        model,
        Type::protocol_with_attribute_members(db, env, attributes),
    ))
}

/// Returns the model class of the model instance type `model`, which can be annotated (see
/// [`annotated_model`]).
fn model_class<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    model: Type<'db>,
) -> Option<StaticClassLiteral<'db>> {
    let class_of = |ty: Type<'db>| ty.nominal_class(db, env)?.static_class_literal(db);
    match model {
        Type::Intersection(intersection) => intersection
            .positive(db)
            .iter()
            .find_map(|element| class_of(*element)),
        _ => class_of(model),
    }
}

/// Returns the type of the attribute `name` that `annotate()` adds to the model instance type
/// `model` (see [`annotated_model`]), or `None` if it adds no such attribute.
fn annotation_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    model: Type<'db>,
    name: &str,
) -> Option<Type<'db>> {
    let Type::Intersection(intersection) = model else {
        return None;
    };
    intersection
        .positive(db)
        .iter()
        .filter(|element| matches!(element, Type::ProtocolInstance(_)))
        .find_map(|element| {
            element
                .member(db, env, name)
                .place
                .ignore_possibly_undefined()
        })
}

/// The shape of the rows that `values_list()` returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValuesListRows {
    /// `values_list("title", "rating")`: a tuple with one element per field.
    Tuple,
    /// `values_list("title", flat=True)`: the value of the single field.
    Flat,
    /// `values_list("title", "rating", named=True)`: a named tuple with one field per field.
    Named,
}

/// Returns the type of a call to `values_list()`, whose rows follow the types of the fields that it
/// names.
///
/// The stubs declare the rows as `Any`. When every field is named by a string literal, the rows
/// follow those fields' types:
/// ```py
/// class Article(models.Model):
///     title = models.CharField(max_length=100)
///     rating = models.IntegerField()
///
/// Article.objects.values_list("title", "rating")  # rows are `tuple[str, int]`
/// Article.objects.values_list("title", flat=True)  # rows are `str`
/// Article.objects.values_list("title", named=True)  # rows are a named tuple with a `title: str`
/// ```
///
/// A name can be an annotation, or follow relations to the fields of other models (see
/// [`resolve_path`]):
/// ```py
/// Book.objects.values_list("author__name", flat=True)  # rows are `str`
/// ```
///
/// Returns `None`, which keeps the declared type, for calls that this does not model: a call
/// without fields, a field that is not a string literal, a name that ends with a transform, such
/// as `"title__length"`, and a combination of arguments that Django rejects.
fn values_list_return_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    receiver: Type<'db>,
    binding: &Binding<'db>,
    arguments: &CallArguments<'_, 'db>,
) -> Option<Type<'db>> {
    // An argument that is not a `bool` literal leaves the shape of the rows unknown.
    let is_set = |name: &str| match binding.parameter_type_by_name(db, name, false).ok()? {
        Some(argument) => argument.as_bool_literal(),
        None => Some(false),
    };
    let rows = match (is_set("flat")?, is_set("named")?) {
        (false, false) => ValuesListRows::Tuple,
        (true, false) => ValuesListRows::Flat,
        (false, true) => ValuesListRows::Named,
        // Django raises a `TypeError` (see `report_values_list_arguments`).
        (true, true) => return None,
    };

    let model = *base_specialization(db, env, binding.return_ty, KnownClass::DjangoQuerySet)?
        .types(db)
        .first()?;
    let model_class = model_class(db, env, model)?;

    // The matched arguments include the bound `self` argument.
    let arguments_with_self = arguments.with_self(Some(receiver));
    let (fields, _) = binding.signature.parameters().variadic()?;
    let columns = binding
        .arguments_for_parameter(&arguments_with_self, fields)
        .map(|(_, field)| {
            let name = field.as_string_literal()?.value(db);
            let ty = annotation_type(db, env, model, name)
                .or_else(|| resolve_path(db, model_class, name).value_type(db, env))?;
            Some((Name::new(name), ty))
        })
        .collect::<Option<Vec<_>>>()?;

    let row = match (rows, columns.as_slice()) {
        (_, []) => return None,
        (ValuesListRows::Tuple, _) => {
            Type::heterogeneous_tuple(db, env, columns.into_iter().map(|(_, ty)| ty))
        }
        // A later `annotate()` adds a column to a row that is a tuple (see `row_with_columns`),
        // which it must not do for the value of a flat row.
        (ValuesListRows::Flat, [(_, ty)]) if ty.exact_tuple_instance_spec(db).is_some() => {
            return None;
        }
        (ValuesListRows::Flat, [(_, ty)]) => *ty,
        // Django raises a `TypeError` (see `report_values_list_arguments`).
        (ValuesListRows::Flat, _) => return None,
        (ValuesListRows::Named, _) => named_row_type(db, env, model_class, columns),
    };

    let queryset = KnownClass::DjangoQuerySet.try_to_class_literal(db, env)?;
    Some(Type::instance(
        db,
        env,
        queryset.apply_specialization(db, |generic_context| {
            generic_context.specialize(db, vec![model, row])
        }),
    ))
}

/// Returns the type of a row of `values_list(..., named=True)` on the model `model` with the
/// columns `columns`. Django creates a namedtuple class named `Row` for the names of each query.
fn named_row_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    model: StaticClassLiteral<'db>,
    columns: impl IntoIterator<Item = (Name, Type<'db>)>,
) -> Type<'db> {
    let fields = columns
        .into_iter()
        .map(|(name, ty)| NamedTupleField {
            name,
            ty,
            default: None,
            definition: None,
        })
        .collect();
    let row = DynamicNamedTupleLiteral::new(
        db,
        Name::new_static("Row"),
        DynamicNamedTupleAnchor::Implicit {
            owner: model,
            spec: NamedTupleSpec::known(db, fields),
        },
    );
    Type::instance(
        db,
        env,
        ClassType::NonGeneric(ClassLiteral::DynamicNamedTuple(row)),
    )
}

/// Reports the arguments of a call to `values_list()` on a Django manager or queryset that Django
/// rejects at runtime, although the stubs accept their types. `arguments` are the arguments of the
/// call, and `bindings` the result of binding them.
///
/// This only checks calls that run Django's own method (see [`is_django_method`]). An override in
/// a class of the project can accept other arguments.
pub(in crate::types) fn report_queryset_call<'db>(
    context: &InferContext<'db, '_>,
    arguments: &ast::Arguments,
    bindings: &Bindings<'db>,
) {
    let db = context.db();
    let env = context.program_environment();
    for binding in bindings.iter_flat() {
        let Type::BoundMethod(bound_method) = binding.callable_type else {
            continue;
        };
        // Check the name first, which is cheaper than checking the class that declares the method.
        if bound_method
            .function(db)
            .is_none_or(|function| function.name(db) != "values_list")
            || !is_django_method(db, env, bound_method.self_instance(db), "values_list")
        {
            continue;
        }
        let Some((_, overload)) = binding.matching_overloads().next() else {
            continue;
        };
        report_values_list_arguments(context, arguments, overload);
    }
}

/// Returns whether the method `name` that runs when it is called on the instance type `receiver` is
/// one of Django's, rather than an override in a class of the project.
///
/// Django's managers run the `QuerySet` methods that they declare, such as `values_list()`, on the
/// `QuerySet` that their `get_queryset()` returns (`BaseManager._get_queryset_methods()` in
/// `django/db/models/manager.py`). For a manager, that `QuerySet` decides, unless the manager class
/// overrides the method itself:
/// ```py
/// class ArticleQuerySet(models.QuerySet["Article"]):
///     def values_list(self, *fields, flat=False, named=False): ...
///
/// class ArticleManager(models.Manager["Article"]):
///     def get_queryset(self) -> ArticleQuerySet: ...
///
/// class Article(models.Model):
///     objects = ArticleQuerySet.as_manager()
///     custom = ArticleManager()
///
/// Article.objects.values_list("title")  # runs `ArticleQuerySet.values_list`
/// Article.custom.values_list("title")  # runs `ArticleQuerySet.values_list`
/// ```
///
/// Returns `false` for a manager whose `get_queryset()` returns a type without a class, such as
/// `Any`, because the method that runs is then unknown.
fn is_django_method<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    receiver: Type<'db>,
    name: &str,
) -> bool {
    if !declaring_class(db, env, receiver, name)
        .is_some_and(|class| is_defined_in_django(db, class))
    {
        return false;
    }
    if !is_field_type(db, env, receiver, KnownClass::DjangoBaseManager) {
        return true;
    }
    // django-stubs declares that `get_queryset()` returns the `QuerySet` class of the manager, the
    // second type argument of `BaseManager`, which covers `as_manager()` and `from_queryset()`.
    receiver
        .member(db, env, "get_queryset")
        .place
        .ignore_possibly_undefined()
        .and_then(|get_queryset| get_queryset.try_call(db, env, &CallArguments::none()).ok())
        .and_then(|bindings| declaring_class(db, env, bindings.return_type(db, env), name))
        .is_some_and(|class| is_defined_in_django(db, class))
}

/// Returns the first class in the MRO of the class of the instance type `ty` whose body declares
/// `name`.
fn declaring_class<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    ty: Type<'db>,
    name: &str,
) -> Option<StaticClassLiteral<'db>> {
    ty.nominal_class(db, env)?
        .iter_mro(db)
        .filter_map(ClassBase::into_class)
        .filter_map(|base| base.static_class_literal(db))
        .find(|base| !class_member(db, base.body_scope(db), name).is_undefined())
}

/// Reports a combination of the arguments of `values_list()` that Django rejects with a
/// `TypeError`: `flat=True` with more than one field, and `flat=True` with `named=True`.
/// ```py
/// Article.objects.values_list("title", "rating", flat=True)
/// Article.objects.values_list("title", flat=True, named=True)
/// ```
///
/// `binding` is the matched overload of the call.
fn report_values_list_arguments<'db>(
    context: &InferContext<'db, '_>,
    arguments: &ast::Arguments,
    binding: &Binding<'db>,
) {
    let db = context.db();
    let is_true = |name: &str| {
        binding
            .parameter_type_by_name(db, name, false)
            .is_ok_and(|ty| ty.and_then(Type::as_bool_literal) == Some(true))
    };
    if !is_true("flat") {
        return;
    }
    let Some(flat) = arguments.find_keyword("flat") else {
        return;
    };
    let message = if is_true("named") {
        "`values_list()` does not accept both `flat=True` and `named=True`"
    } else if arguments
        .args
        .iter()
        // An unpacked argument can hold no fields.
        .filter(|argument| !argument.is_starred_expr())
        .count()
        > 1
    {
        "`values_list()` does not accept `flat=True` with more than one field"
    } else {
        return;
    };
    if let Some(builder) = context.report_lint(&INVALID_ARGUMENT_TYPE, flat) {
        builder.into_diagnostic(message);
    }
}
