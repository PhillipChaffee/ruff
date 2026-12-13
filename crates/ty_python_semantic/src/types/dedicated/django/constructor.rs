//! The keyword arguments that a model's constructor accepts for its fields.

use ruff_python_ast::name::Name;
use rustc_hash::FxHashSet;
use ty_module_resolver::KnownModule;
use ty_python_core::place_table;

use crate::place::known_module_symbol;
use crate::types::member::class_member;
use crate::types::{
    ClassBase, KnownClass, Parameter, Parameters, Signature, Specialization, StaticClassLiteral,
    Type, UnionType,
};
use crate::{Db, ProgramEnvironment};

use super::definitions::is_defined_in_django;
use super::inheritance::parent_link_names;
use super::managers::ModelKeywords;
use super::{
    Field, abstract_base_fields, field_write_type, is_field_type, model_metadata, own_model_fields,
    primary_key_field,
};

/// Returns the `__init__` method of the model `class`, specialized with `specialization`, with a
/// keyword parameter for each name that Django's `Model.__init__` accepts, or else the `__init__`
/// that the model inherits (see [`inherited_init`]).
///
/// The stubs declare `Model.__init__(self, *args: Any, **kwargs: Any)`, but Django raises a
/// `TypeError` for a keyword that names neither a field nor a property of the model:
/// ```py
/// class Book(models.Model):
///     title = models.CharField(max_length=200)
///
/// Book(subtitle="Dune")  # TypeError: Book() got unexpected keyword arguments: 'subtitle'
/// ```
///
/// For this model, the method is `def __init__(self, /, *args: Any, title: ... = ..., id: ... = ...,
/// pk: ... = ..., **kwargs: Model | None) -> None`, with the keyword parameters from
/// [`field_keyword_parameters`]. Django assigns positional arguments to the fields in order, and we
/// do not check them.
///
/// A base class between the model and `Model` that defines `__init__` decides which arguments the
/// model accepts, so the model keeps that method. It also keeps the inherited method where
/// [`field_keyword_parameters`] cannot list every keyword.
pub(super) fn init_method<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: StaticClassLiteral<'db>,
    specialization: Option<Specialization<'db>>,
) -> Option<Type<'db>> {
    // The member lookup synthesizes `__init__` only for a class body that does not define it, so
    // only the base classes after `class` can define one.
    let inherits_init = class
        .iter_mro(db, specialization)
        .skip(1)
        .filter_map(ClassBase::into_class)
        .filter_map(|base| base.static_class_literal(db))
        .take_while(|base| !base.is_known(db, KnownClass::DjangoModel))
        .any(|base| body_defines(db, base, "__init__"));
    let keywords = if inherits_init {
        None
    } else {
        field_keyword_parameters(db, env, class, specialization, ModelKeywords::Constructor)
    };
    let Some(keywords) = keywords else {
        return inherited_init(db, class, specialization);
    };
    let instance = Type::instance(
        db,
        env,
        class.apply_optional_specialization(db, specialization),
    );
    // Django also accepts any other name that `Options.get_field()` finds, and assigns the value
    // to the attribute of that name. Such a name is the query name of a reverse relation, which
    // the target model of the relation does not list:
    // ```py
    // class Kitchen(models.Model):
    //     venue = models.OneToOneField(Venue, related_name="kitchen", on_delete=models.CASCADE)
    //
    // Venue(kitchen=kitchen)  # Django sets `venue.kitchen`.
    // ```
    // The attribute of a reverse one-to-one relation accepts a model instance or `None`, so the
    // other keywords take these values. A misspelled field name with a field value, such as a
    // string, is still an error.
    let other_names = Parameter::keyword_variadic(Name::new_static("kwargs")).with_annotated_type(
        UnionType::from_elements(
            db,
            env,
            [
                KnownClass::DjangoModel.to_instance(db, env),
                Type::none(db, env),
            ],
        ),
    );
    let parameters = [
        Parameter::positional_only(Some(Name::new_static("self"))).with_annotated_type(instance),
        Parameter::variadic(Name::new_static("args")).with_annotated_type(Type::any()),
    ]
    .into_iter()
    .chain(keywords)
    .chain([other_names]);
    Some(Type::function_like_callable(
        db,
        Signature::new(Parameters::standard(parameters), Type::none(db, env)),
    ))
}

/// Returns the `__init__` method that the model `class`, specialized with `specialization`,
/// inherits: the one that the first class body after `class` in its MRO defines. Base classes of
/// unknown type are skipped.
///
/// This is the method that Python finds. The member lookup would instead stop at the `__init__`
/// that we synthesize for a concrete model base, which lists only the keywords of that base. Here,
/// a library's `PriceField` adds a `rent_currency` field to `Store`, so we cannot list the keywords
/// of `Store`, and the `__init__` of `Shop` would reject `rent_currency`:
/// ```py
/// class Shop(models.Model):
///     name = models.CharField(max_length=50)
///
/// class Store(Shop):
///     rent = PriceField(max_digits=10, decimal_places=2)
///
/// Store(name="x", rent_currency="EUR")  # Django accepts both keywords.
/// ```
fn inherited_init<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
    specialization: Option<Specialization<'db>>,
) -> Option<Type<'db>> {
    class
        .iter_mro(db, specialization)
        .skip(1)
        .filter_map(ClassBase::into_class)
        .find_map(|base| {
            let body = base.static_class_literal(db)?.body_scope(db);
            let init = class_member(db, body, "__init__").ignore_possibly_undefined()?;
            Some(base.specialize_type(db, init))
        })
}

/// Returns a keyword-only parameter for each name that Django's `Model.__init__` accepts for the
/// model `class`, specialized with `specialization`, or `None` if we cannot see every such name.
///
/// The names are:
/// - each field other than a many-to-many field, under the name that its `name` argument gives
///   it, including the fields that the model inherits from abstract models;
/// - the same fields of each concrete model that the model inherits from, as a child in
///   multi-table inheritance or a proxy model does;
/// - `<parent>_ptr` and `<parent>_ptr_id` for each link to a concrete parent in multi-table
///   inheritance (see [`parent_link_names`]);
/// - `<field>_id` for each foreign key;
/// - `pk`, and `id` if the model or a concrete model that it inherits from has an automatic
///   primary key;
/// - each property of the model and of its base classes.
///
/// A parameter has the type of the values that an assignment to the attribute accepts. A foreign
/// key accepts less (see [`field_value_type`]), and a property accepts any value. Every parameter
/// is optional, because Django gives an omitted field its default value.
///
/// `QuerySet.update()` takes the same names, and `kind` selects whose keywords these are. With
/// [`ModelKeywords::Fields`], for `update()`, a foreign key accepts what an assignment accepts,
/// including a query expression, because `update()` writes the column directly.
///
/// We cannot see every name, and return `None`, for a model that:
/// - has a base class of unknown type, which can add fields and properties;
/// - has a metaclass other than Django's `ModelBase`, which can add fields, as django-mptt's does;
/// - is abstract: Django creates no instance of it, so a call to its type creates an instance of a
///   concrete subclass, which can have more fields. django-stubs also uses Django's own abstract
///   models in place of a project's model, such as `AbstractBaseUser` for the class that
///   `get_user_model()` returns;
/// - has a field whose class is not one of Django's own and overrides `contribute_to_class()`,
///   which can add more fields, as django-money's `MoneyField` adds a currency field.
pub(super) fn field_keyword_parameters<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: StaticClassLiteral<'db>,
    specialization: Option<Specialization<'db>>,
    kind: ModelKeywords,
) -> Option<Box<[Parameter<'db>]>> {
    let model_base = known_module_symbol(db, env, KnownModule::DjangoDbModelsBase, "ModelBase")
        .place
        .ignore_possibly_undefined()?;
    if class.metaclass(db) != model_base || model_metadata(db, class).is_abstract {
        return None;
    }

    let mut properties: Vec<Name> = Vec::new();
    // `class` itself and each concrete model that it inherits from. Django accepts the fields of
    // all of them.
    let mut models: Vec<StaticClassLiteral<'db>> = Vec::new();
    let mut parent_links: Vec<Name> = Vec::new();
    for base in class.iter_mro(db, specialization) {
        let base = match base {
            ClassBase::Class(base) => base.static_class_literal(db)?,
            ClassBase::Generic | ClassBase::Protocol | ClassBase::TypedDict(_) => continue,
            ClassBase::Any | ClassBase::Dynamic(_) | ClassBase::Divergent(_) => return None,
        };
        if base.is_django_model(db) {
            if !model_metadata(db, base).is_abstract {
                models.push(base);
            }
            // A model has the parent links of each model that it inherits from, including those
            // of an abstract model, which Django copies into the model.
            parent_links.extend(parent_link_names(db, base));
        }
        // Django's `_meta._property_names` includes the properties of every class in the MRO,
        // also of those that are not models. Those of `object`, such as `__class__`, are not
        // Python properties.
        if !base.is_known(db, KnownClass::Object) {
            properties.extend(own_property_names(db, base).iter().cloned());
        }
    }

    let instance = Type::instance(
        db,
        env,
        class.apply_optional_specialization(db, specialization),
    );
    // The values that an assignment to the attribute `attribute`, a field or a property that
    // Django adds, accepts on an instance of the model. Each of them defines a setter.
    let write_type =
        |attribute: Type<'db>| field_write_type(db, env, instance, attribute, Type::any());
    let attribute = |name: &str| {
        instance
            .class_member(db, env, name)
            .place
            .ignore_possibly_undefined()
    };

    let mut keywords: Vec<(Name, Type<'db>)> = Vec::new();
    for field in models.iter().flat_map(|&model| model_fields(db, model)) {
        if adds_fields(db, env, field) {
            return None;
        }
        // Django prohibits assigning to a many-to-many field, so the constructor raises a
        // `TypeError` for its name. The relation is set with the manager once the instance is
        // saved.
        if is_field_type(db, env, field.ty, KnownClass::DjangoManyToManyField) {
            continue;
        }
        // The same test that decides whether the model has a `<field>_id` attribute.
        let is_foreign_key = is_field_type(db, env, field.ty, KnownClass::DjangoForeignKey);
        // The attribute has the field's resolved type, such as the target of a foreign key that
        // is named by a string.
        let ty = match attribute(&field.name) {
            Some(field_attribute) if is_foreign_key && kind == ModelKeywords::Constructor => {
                field_value_type(db, env, field_attribute).unwrap_or_else(Type::any)
            }
            Some(field_attribute) => write_type(field_attribute),
            None => Type::any(),
        };
        keywords.push((field.name.clone(), ty));
        if is_foreign_key {
            let id = Name::concat(&[&field.name, "_id"]);
            let ty = attribute(&id).map_or_else(Type::any, write_type);
            keywords.push((id, ty));
        }
    }
    for name in parent_links {
        let ty = attribute(&name).map_or_else(Type::any, write_type);
        keywords.push((name, ty));
    }

    // A child in multi-table inheritance that declares its own primary key still has the
    // automatic `id` of its parent:
    // ```py
    // class Ebook(Book):
    //     book = models.OneToOneField(Book, models.CASCADE, parent_link=True, primary_key=True)
    //
    // Ebook(id=1)  # Django accepts `id`, the primary key of `Book`.
    // ```
    let has_automatic_id = models
        .iter()
        .any(|&model| primary_key_field(db, env, model, None, "id").is_some());
    if has_automatic_id {
        let ty = attribute("id").map_or_else(Type::any, write_type);
        keywords.push((Name::new_static("id"), ty));
    }
    // The stubs declare `Model.pk` as an attribute, but Django's `pk` is a property.
    let ty = attribute("pk").map_or_else(Type::any, write_type);
    keywords.push((Name::new_static("pk"), ty));
    keywords.extend(properties.into_iter().map(|name| (name, Type::any())));

    // A name can come from more than one class: a property that a model overrides, or a field
    // that replaces a property of a base class. The first keyword wins. That is the field, which
    // comes before every property, or the property of the class that is first in the MRO.
    let mut seen = FxHashSet::default();
    Some(
        keywords
            .into_iter()
            .filter(|(name, _)| seen.insert(name.clone()))
            .map(|(name, ty)| {
                Parameter::keyword_only(name)
                    .with_annotated_type(ty)
                    .with_default_type(ty)
            })
            .collect(),
    )
}

/// Returns the fields of the class body of the model `class`, followed by the fields that Django
/// copies into `class` from its abstract bases (see [`abstract_base_fields`]).
fn model_fields<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
) -> impl Iterator<Item = &'db Field<'db>> {
    own_model_fields(db, class).iter().chain(
        abstract_base_fields(db, class)
            .iter()
            .filter_map(move |copied| own_model_fields(db, copied.declared_in).get(copied.index)),
    )
}

/// Returns whether the class of `field` can add more fields to its model: a class outside Django,
/// or a base class of it, defines `contribute_to_class()`, which Django calls to add the field.
///
/// The stubs declare what Django's own field classes add, but not what a library's field class adds:
/// ```py
/// class MoneyField(models.DecimalField):
///     def contribute_to_class(self, cls, name, **kwargs):
///         super().contribute_to_class(cls, name, **kwargs)
///         cls.add_to_class(f"{name}_currency", CurrencyField())
/// ```
fn adds_fields<'db>(db: &'db dyn Db, env: &ProgramEnvironment<'db>, field: &Field<'db>) -> bool {
    field.ty.nominal_class(db, env).is_some_and(|field_class| {
        field_class
            .iter_mro(db)
            .filter_map(ClassBase::into_class)
            .filter_map(|base| base.static_class_literal(db))
            .filter(|&base| !is_defined_in_django(db, base))
            .any(|base| body_defines(db, base, "contribute_to_class"))
    })
}

/// Returns whether the class body of `class` defines `name`.
fn body_defines(db: &dyn Db, class: StaticClassLiteral<'_>, name: &str) -> bool {
    class_member(db, class.body_scope(db), name)
        .ignore_possibly_undefined()
        .is_some()
}

/// Returns the values that the constructor accepts for the foreign key `field`: the first type
/// argument of its `Field` base, such as `Author` for `ForeignKey[Author, Author]`.
///
/// The constructor assigns a foreign key through Django's relation descriptor, which raises a
/// `ValueError` for a value that is neither a model instance nor `None`. The stubs declare
/// `Field.__set__(self, instance, value: _ST_contra | Combinable)`, which also accepts a query
/// expression, such as `F("author")`, that only `update()` can set.
fn field_value_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    field: Type<'db>,
) -> Option<Type<'db>> {
    let (_, specialization) = field
        .nominal_class(db, env)?
        .iter_mro(db)
        .filter_map(ClassBase::into_class)
        .find(|base| base.is_known(db, KnownClass::DjangoField))?
        .static_class_literal_and_specialization(db)?;
    specialization?.types(db).first().copied()
}

/// Returns the names of the properties that the class body of `class` defines.
#[salsa::tracked(
    returns(deref),
    cycle_initial=|_, _, _, _| Box::default(),
    heap_size=ruff_memory_usage::heap_size,
)]
fn own_property_names<'db>(db: &'db dyn Db, class: StaticClassLiteral<'db>) -> Box<[Name]> {
    let scope = class.body_scope(db);
    place_table(db, scope)
        .symbols()
        .filter(|symbol| {
            matches!(
                class_member(db, scope, symbol.name()).ignore_possibly_undefined(),
                Some(Type::PropertyInstance(_))
            )
        })
        .map(|symbol| symbol.name().clone())
        .collect()
}
