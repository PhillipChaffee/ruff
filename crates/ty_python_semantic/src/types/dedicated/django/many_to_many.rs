//! The forward side of many-to-many fields: the related model and the intermediate model that the
//! manager of a field is typed with, including the intermediate model that Django creates.

use ruff_python_ast::name::Name;

use crate::types::class::{ClassLiteral, DynamicClassAnchor, DynamicClassLiteral};
use crate::types::{ClassBase, ClassType, KnownClass, StaticClassLiteral, Type};
use crate::{Db, ProgramEnvironment};

use super::relation_targets::{Relation, relation_target};

/// Returns the type of the many-to-many field `field_name` of the concrete model `model`, which
/// creates `relation` and whose type according to the stubs is `ty`, with the related model and the
/// intermediate model that the field names. Returns `None` if `ty` is not a many-to-many field or
/// has no type arguments.
///
/// django-stubs gives `ManyToManyField` two type parameters: the related model and the model of
/// the intermediate table. An instance of the model reads the field as a `ManyRelatedManager` with
/// the same type arguments, and the model reads it as a descriptor whose `through` attribute is the
/// intermediate model. The stubs infer each type argument only from a model class. A model named
/// by a string reads as `Any`, and so does the intermediate model that Django creates when the
/// field has no `through` argument:
/// ```py
/// class Book(models.Model):
///     tags = models.ManyToManyField(Tag)
///     authors = models.ManyToManyField("Author", through="Authorship")
/// ```
///
/// We resolve the `to` and `through` arguments with [`relation_target`], which accepts a model
/// class as well as a string, and create the missing intermediate model with
/// [`automatic_through_model`]. Here, `tags` has type `ManyToManyField[Tag, Book_tags]`, and
/// `authors` has type `ManyToManyField[Author, Authorship]`. A model that we cannot resolve keeps
/// the type that the stubs give it. If we cannot resolve the related model, the intermediate model
/// that Django creates also keeps that type, because Django names its foreign keys after the
/// related model.
///
/// The result is an instance of `ManyToManyField` itself, also when the class of the field is a
/// subclass of `ManyToManyField`.
pub(super) fn many_to_many_field_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    model: ClassType<'db>,
    field_name: &str,
    relation: &Relation<'db>,
    ty: Type<'db>,
) -> Option<Type<'db>> {
    let source = model.static_class_literal(db)?;
    let (field_class, specialization) = ty
        .nominal_class(db, env)?
        .iter_mro(db)
        .filter_map(ClassBase::into_class)
        .find(|base| base.is_known(db, KnownClass::DjangoManyToManyField))?
        .static_class_literal_and_specialization(db)?;
    let &[to, through] = specialization?.types(db) else {
        return None;
    };

    let instance =
        |class: StaticClassLiteral<'db>| Type::instance(db, env, class.default_specialization(db));
    let to_class = relation_target(db, source, relation.to);
    let through = match relation.through {
        Some(reference) => relation_target(db, source, reference).map_or(through, instance),
        None => to_class
            .and_then(|to| automatic_through_model(db, env, model, source, field_name, to))
            .unwrap_or(through),
    };
    let to = to_class.map_or(to, instance);
    Some(Type::instance(
        db,
        env,
        field_class.apply_specialization(db, |generic_context| {
            generic_context.specialize(db, vec![to, through])
        }),
    ))
}

/// Returns an instance of the model of the intermediate table that Django creates for the
/// many-to-many field `field_name` of the concrete model `model`, whose class is `source`, and the
/// related model `to`. Returns `None` if either model has no `pk` attribute.
///
/// Django names the intermediate model after `model` and the field, and gives it a foreign key to
/// each of the two models, named after the model in lowercase. If the two names are the same, as
/// in a relation from a model to itself, the foreign keys are named `from_<model>` and
/// `to_<model>`:
/// ```py
/// class Book(models.Model):
///     tags = models.ManyToManyField(Tag)
///
/// # Book.tags.through is the model `Book_tags`, with the foreign keys `book` and `tag`.
/// ```
///
/// The model has no field definitions in the source, so we give its members the types that the
/// fields would have in a model class: each foreign key is a `ForeignKey` field, which an instance
/// of the intermediate model reads as an instance of the related model. `<foreign key>_id` has the
/// type of the primary key of that model, and `id` and `pk` have the type of the automatic primary
/// key.
fn automatic_through_model<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    model: ClassType<'db>,
    source: StaticClassLiteral<'db>,
    field_name: &str,
    to: StaticClassLiteral<'db>,
) -> Option<Type<'db>> {
    let source_instance = Type::instance(db, env, model);
    let to_instance = Type::instance(db, env, to.default_specialization(db));
    let primary_key = |instance: Type<'db>| {
        instance
            .member(db, env, "pk")
            .place
            .ignore_possibly_undefined()
    };
    let foreign_key = |instance: Type<'db>| {
        KnownClass::DjangoForeignKey.to_specialized_instance(db, env, &[instance, instance])
    };

    let source_name = source.name(db).to_lowercase();
    let to_name = to.name(db).to_lowercase();
    let (source_name, to_name) = if source_name == to_name {
        (format!("from_{source_name}"), format!("to_{to_name}"))
    } else {
        (source_name, to_name)
    };
    let id = KnownClass::Int.to_instance(db, env);
    let members: Box<[(Name, Type<'db>)]> = Box::new([
        (Name::new_static("id"), id),
        (Name::new_static("pk"), id),
        (
            Name::new(format!("{source_name}_id")),
            primary_key(source_instance)?,
        ),
        (
            Name::new(format!("{to_name}_id")),
            primary_key(to_instance)?,
        ),
        (Name::new(source_name), foreign_key(source_instance)),
        (Name::new(to_name), foreign_key(to_instance)),
    ]);

    let through = DynamicClassLiteral::new(
        db,
        Name::new(format!("{}_{field_name}", source.name(db))),
        DynamicClassAnchor::Implicit {
            owner: source,
            explicit_bases: Box::new([KnownClass::DjangoModel.to_class_literal(db, env)]),
        },
        members,
        false,
        None,
    );
    Some(Type::instance(
        db,
        env,
        ClassLiteral::Dynamic(through).default_specialization(db),
    ))
}
