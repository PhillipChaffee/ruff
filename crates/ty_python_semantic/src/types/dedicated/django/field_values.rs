//! The value types of model fields that the stubs of the field classes cannot declare: fields whose
//! class converts its values, fields that the `name` argument renames, relation fields whose
//! target the stubs cannot infer or whose target is a proxy model, and many-to-many fields (see
//! [`many_to_many_field_type`]). It also refines the managers that a model declares, `create()`
//! and `update()` of Django's managers and `QuerySet`s (see the `managers` module), the operators
//! that combine two `QuerySet`s (see [`combining_operator_method`]), and the model attributes that
//! other libraries set up (see [`contributed_attribute_type`]).

use crate::types::member::class_member;
use crate::types::{
    ClassBase, ClassType, KnownClass, Specialization, StaticClassLiteral, Type, UnionType,
};
use crate::{Db, ProgramEnvironment};

use super::definitions::is_defined_in_django;
use super::integrations::contributed_attribute_type;
use super::managers::{ModelKeywords, bound_manager, model_keywords_method};
use super::many_to_many::many_to_many_field_type;
use super::queryset::combining_operator_method;
use super::relation_targets::{concrete_model, relation_target};
use super::{Field, is_field_type, model_metadata, own_model_fields};

/// A member of a class body as Django creates it, when that differs from the member's definition.
pub(in crate::types) enum RefinedMember<'db> {
    /// The member has this type instead of the type of its definition.
    Type(Type<'db>),
    /// The model has no member with this name.
    Unbound,
}

/// Returns how Django creates the member `name` of the class `class`, specialized with
/// `specialization`, whose type in the class body is `ty`, or `None` if the member keeps that type.
///
/// Besides the fields of a model, this covers the members whose types depend on a model: the
/// managers that a model declares, and `create()` and `update()` of Django's managers and
/// `QuerySet`s, which the `managers` module works out, and the operators that combine two
/// `QuerySet`s. It also covers the attributes of a model that other libraries set up (see
/// [`contributed_attribute_type`]).
pub(in crate::types) fn refined_class_member<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: StaticClassLiteral<'db>,
    specialization: Option<Specialization<'db>>,
    name: &str,
    ty: Type<'db>,
) -> Option<RefinedMember<'db>> {
    // `create()` and `update()` of a manager or a `QuerySet` take the keywords of its model. These
    // classes are not models.
    if let Some(keywords) = ModelKeywords::of_method(name)
        && let Some(method) = model_keywords_method(db, env, class, specialization, ty, keywords)
    {
        return Some(RefinedMember::Type(method));
    }
    // The operators that combine two `QuerySet`s take any `QuerySet` of the same model.
    if matches!(name, "__and__" | "__or__" | "__xor__")
        && let Some(method) = combining_operator_method(db, env, class, specialization, ty)
    {
        return Some(RefinedMember::Type(method));
    }
    // Django adds fields only to model classes. In any other class, a field is an ordinary class
    // attribute.
    if !class.is_django_model(db) {
        return None;
    }
    let field = own_model_fields(db, class)
        .iter()
        .find(|field| field.symbol == name);
    // Django creates the attribute of a renamed field only under its new name (see
    // `renamed_field`), so the name it is assigned to in the class body does not exist:
    // ```py
    // class Article(models.Model):
    //     views = models.IntegerField(name="view_count")
    //
    // # Article().views does not exist.
    // ```
    if field.is_some_and(|field| field.name != name) {
        return Some(RefinedMember::Unbound);
    }
    if let Some(ty) = converted_field_type(db, env, ty) {
        return Some(RefinedMember::Type(ty));
    }
    // Django binds a manager that the class body declares to the model. django-stubs already binds
    // the managers of Django's own models, such as `objects: ClassVar[UserManager[Self]]` of
    // `AbstractUser`, to each subclass through `Self`.
    if !is_defined_in_django(db, class)
        && let Some(manager) = bound_manager(db, env, class, ty)
    {
        return Some(RefinedMember::Type(manager));
    }
    // An object from another library can replace itself when Django creates the model.
    if let Some(ty) = contributed_attribute_type(db, env, ty) {
        return Some(RefinedMember::Type(ty));
    }
    // A relation field reads as its target, and a many-to-many field as a manager for its target,
    // also where the stubs cannot infer the target (see `relation_field_type`).
    let field = field?;
    let model = class.apply_optional_specialization(db, specialization);
    relation_field_type(db, env, model, field, ty).map(RefinedMember::Type)
}

/// Returns the type of the relation field `field` of the model `model`, whose type according to
/// the stubs is `ty`, with the target that the field names. Returns `None` if `field` is not a
/// relation field or if `model` is abstract. For a foreign key or a one-to-one field, it also
/// returns `None` if the stubs infer a target that is not a proxy model, or if we cannot resolve
/// the target.
///
/// django-stubs infers the target of a foreign key or a one-to-one field from the type parameters of
/// the field class, which its constructor sets from a model class. A target given as a string, or
/// any target of a field class that has no type parameters, reads as `Any`:
/// ```py
/// class PlainForeignKey(models.ForeignKey):
///     pass
///
/// class Book(models.Model):
///     author = models.ForeignKey("Author", on_delete=models.CASCADE)
///     editor = PlainForeignKey(Author, null=True, on_delete=models.SET_NULL)
/// ```
///
/// For such a field, we resolve the target with [`relation_target`] and specialize the nearest
/// generic base of the field class with it. Here, `author` has type `ForeignKey[Author, Author]`,
/// and `editor` has type `ForeignKey[Author | None, Author | None]`.
///
/// A relation to a proxy model reads as the proxy model, but Django checks an assigned instance
/// only against the concrete model of the proxy model (see [`concrete_model`]). The field accepts
/// any instance of that model, whether the stubs infer the target or not:
/// ```py
/// class BookProxy(Book):
///     class Meta:
///         proxy = True
///
/// class Reader(models.Model):
///     favourite = models.ForeignKey(BookProxy, on_delete=models.CASCADE)
/// ```
///
/// Here, `favourite` has type `ForeignKey[Book, BookProxy]`.
///
/// A many-to-many field reads as a manager whose type arguments are the target and the model of the
/// intermediate table. Its type comes from [`many_to_many_field_type`].
pub(super) fn relation_field_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    model: ClassType<'db>,
    field: &Field<'db>,
    ty: Type<'db>,
) -> Option<Type<'db>> {
    let relation = field.relation.as_deref()?;
    let source = model.static_class_literal(db)?;
    // Django resolves `"self"` and bare names for each concrete model that inherits a field from an
    // abstract model (see `synthesized_member`), so the abstract model has no target of its own.
    if model_metadata(db, source).is_abstract {
        return None;
    }
    // A many-to-many field reads as a manager for its target, not as an instance of the target.
    if relation.is_many_to_many() {
        return many_to_many_field_type(db, env, model, &field.name, relation, ty);
    }

    let instance = Type::instance(db, env, model);
    // `Err` means that the call to `__get__` is invalid, and `Ok(None)` that the field class
    // defines no `__get__`.
    let Ok(Some(read)) =
        ty.try_call_dunder_get(db, env, Some(instance), instance.to_meta_type(db, env))
    else {
        return None;
    };
    let read_ty = read
        .return_type
        .filter_union(db, env, |element| !element.is_none(db));
    let target = if read_ty.is_dynamic() {
        relation_target(db, source, relation.to)?.default_specialization(db)
    } else {
        read_ty.nominal_class(db, env)?
    };
    let accepted = concrete_model(db, target).unwrap_or(target);
    // A target that the stubs infer takes precedence, unless it is a proxy model: the stubs accept
    // only instances of the proxy model.
    if !read_ty.is_dynamic() && accepted == target {
        return None;
    }

    let value_ty = |class: ClassType<'db>| {
        let value = Type::instance(db, env, class);
        if field.metadata.null {
            UnionType::from_elements(db, env, [value, Type::none(db, env)])
        } else {
            value
        }
    };
    let field_class = ty.nominal_class(db, env)?.static_class_literal(db)?;
    specialized_field_type(db, env, field_class, value_ty(accepted), value_ty(target))
}

/// Returns the type of the renamed field of the model `class` whose new attribute name is `name`,
/// specialized with `specialization`, or `None` if `class` has no such field.
///
/// A field is renamed by the keyword argument `name=` of its constructor call. Django creates its
/// attribute under the new name:
/// ```py
/// class Article(models.Model):
///     views = models.IntegerField(name="view_count")
///
/// # Article().view_count has type int.
/// ```
pub(super) fn renamed_field<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
    specialization: Option<Specialization<'db>>,
    name: &str,
) -> Option<Type<'db>> {
    own_model_fields(db, class)
        .iter()
        .find(|field| field.name == name && field.symbol != name)
        .map(|field| field.ty.apply_optional_specialization(db, specialization))
}

/// Returns the type of a field `ty` whose class converts its values and declares their types only
/// in its conversion methods, or `None` for any other field.
///
/// Django converts a value read from the database with the field's `from_db_value()`, and a value
/// assigned to the field with `to_python()` when the model is validated. A field class outside
/// Django that overrides them, without type arguments for the field class it extends, otherwise
/// gets the value types of that class, which are usually wrong:
/// ```py
/// class ListField(models.CharField):
///     def from_db_value(self, value, expression, connection) -> list[str]:
///         return value.split(",")
/// ```
///
/// The values of such a field have the declared return type of `from_db_value()`, or else of
/// `to_python()`, or `Any` if neither method declares one. Any value can be assigned, because the
/// field converts it when the instance is saved. A field class that declares its type arguments,
/// as in `class ListField(models.CharField[list[str], list[str]])`, keeps them.
fn converted_field_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    ty: Type<'db>,
) -> Option<Type<'db>> {
    // A foreign key, including a one-to-one field, reads as an instance of its related model,
    // whatever its conversion methods return. A many-to-many field reads as a manager, and Django
    // never converts its values: they are rows of the intermediate table.
    if !is_field_type(db, env, ty, KnownClass::DjangoField)
        || is_field_type(db, env, ty, KnownClass::DjangoForeignKey)
        || is_field_type(db, env, ty, KnownClass::DjangoManyToManyField)
    {
        return None;
    }
    let field_class = ty.nominal_class(db, env)?.static_class_literal(db)?;

    // The stubs declare the value types of Django's own field classes, so only the methods and
    // bases of the classes outside Django matter.
    let own_classes: Vec<StaticClassLiteral<'db>> = field_class
        .iter_mro(db, None)
        .filter_map(ClassBase::into_class)
        .filter_map(|base| base.static_class_literal(db))
        .filter(|&base| !is_defined_in_django(db, base))
        .collect();
    let declares_value_types = own_classes.iter().any(|class| {
        class.explicit_bases(db).iter().any(|&base| {
            matches!(base, Type::GenericAlias(alias) if is_field_type(
                db,
                env,
                Type::instance(db, env, ClassType::Generic(alias)),
                KnownClass::DjangoField,
            ))
        })
    });
    if declares_value_types {
        return None;
    }

    // The first definition of the method `name` in a class outside Django.
    let conversion_method = |name: &str| {
        own_classes.iter().find_map(|class| {
            class_member(db, class.body_scope(db), name).ignore_possibly_undefined()
        })
    };
    let from_db_value = conversion_method("from_db_value");
    let to_python = conversion_method("to_python");
    if from_db_value.is_none() && to_python.is_none() {
        return None;
    }

    // The annotated return type of a conversion method. An unannotated method has no declared
    // return type, and we do not use its inferred one. An overloaded method, and a method whose
    // decorator makes it something other than a plain function, have none either.
    let declared_return_type = |method: Type<'db>| {
        if let Some(function) = method.as_function_literal()
            && function.has_explicit_return_annotation(db)
            && let [signature] = function.signature(db).overloads.as_slice()
        {
            Some(signature.return_ty)
        } else {
            None
        }
    };
    let read = from_db_value
        .and_then(declared_return_type)
        .or_else(|| to_python.and_then(declared_return_type))
        .unwrap_or_else(Type::any);
    specialized_field_type(db, env, field_class, Type::any(), read)
}

/// Returns the type of an instance of the field class `field_class` whose values are assigned as
/// `write` and read as `read`.
///
/// The stubs give each field class two type parameters, for the values that can be assigned to
/// the field and for the values that it holds. A subclass that does not declare them is
/// specialized as its nearest generic base class.
fn specialized_field_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    field_class: StaticClassLiteral<'db>,
    write: Type<'db>,
    read: Type<'db>,
) -> Option<Type<'db>> {
    let generic_class = field_class
        .iter_mro(db, None)
        .filter_map(ClassBase::into_class)
        .filter_map(|base| base.static_class_literal(db))
        .find(|base| {
            base.generic_context(db)
                .is_some_and(|generic_context| generic_context.len(db) == 2)
        })?;
    Some(Type::instance(
        db,
        env,
        generic_class.apply_specialization(db, |generic_context| {
            generic_context.specialize(db, vec![write, read])
        }),
    ))
}
