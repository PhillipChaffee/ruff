//! Multi-table inheritance: the link from a model to each concrete model that it inherits from.

use ruff_python_ast::name::Name;

use crate::types::{ClassType, Specialization, StaticClassLiteral, Type, UnionType};
use crate::{Db, ProgramEnvironment};

use super::relation_targets::{concrete_model, relation_target};
use super::{
    abstract_base_fields, field_write_type, model_metadata, own_model_fields, writable_property,
};

/// The link from a model to one of its concrete parents in multi-table inheritance.
///
/// Django adds a `OneToOneField` named `<parent>_ptr` to a model for each concrete model that the
/// model lists as a base, where `<parent>` is the lowercase name of that model. The field's
/// `<parent>_ptr_id` attribute holds the parent's primary key:
/// ```py
/// class Book(models.Model):
///     pass
///
/// class Ebook(Book):  # Django adds `book_ptr`, and with it `book_ptr_id`.
///     pass
/// ```
#[derive(Debug, Clone, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
struct ParentLink<'db> {
    /// The lowercase name of the parent model.
    name: Name,
    /// The parent model, whose database table the link refers to.
    parent: ClassType<'db>,
}

/// Returns the links that Django adds to the model `class` for its concrete parents, in the order
/// of the base classes of `class`.
///
/// The parent of a base class is the base's concrete model (see [`concrete_model`]): the base
/// itself, or the concrete model of a proxy model. An abstract base passes on the links of its own
/// concrete parents, which Django adds to the abstract model as well. A base class that has no
/// concrete model, such as an abstract model without a concrete parent, adds no link.
///
/// A proxy model has no links. A `OneToOneField` declared with `parent_link=True`, in the class
/// body or in an abstract base that Django copies it from, replaces the automatic link to the model
/// that it relates to.
#[salsa::tracked(
    returns(deref),
    cycle_initial=|_, _, _, _| Box::default(),
    heap_size=ruff_memory_usage::heap_size,
)]
fn parent_links<'db>(db: &'db dyn Db, class: StaticClassLiteral<'db>) -> Box<[ParentLink<'db>]> {
    // A proxy model uses the database table of its concrete model, so it has no table to link.
    if model_metadata(db, class).is_proxy {
        return Box::default();
    }
    // The parent links declared in the class body and those that the model copies from its abstract
    // bases. Django ignores `parent_link=True` on a relation field other than a `OneToOneField`. A
    // link to a parent that we cannot resolve does not replace any automatic link: a missing
    // attribute would be a false positive, while an extra one only hides a mistake.
    let copied_fields = abstract_base_fields(db, class)
        .iter()
        .filter_map(|copied| own_model_fields(db, copied.declared_in).get(copied.index));
    let explicit_links: Vec<StaticClassLiteral<'db>> = own_model_fields(db, class)
        .iter()
        .chain(copied_fields)
        .filter(|field| field.metadata.parent_link)
        .filter_map(|field| field.relation.as_deref())
        .filter(|relation| relation.is_one_to_one())
        .filter_map(|relation| relation_target(db, class, relation.to))
        .collect();
    class
        .explicit_bases(db)
        .iter()
        .filter_map(|base| concrete_model(db, base.to_class_type(db)?))
        .filter(|parent| {
            parent
                .static_class_literal(db)
                .is_none_or(|parent| !explicit_links.contains(&parent))
        })
        .map(|parent| ParentLink {
            name: Name::new(parent.name(db).to_lowercase()),
            parent,
        })
        .collect()
}

/// Returns the attributes that the parent links of the model `class` add: `<parent>_ptr` and
/// `<parent>_ptr_id` for each link (see [`parent_link_member`]).
pub(super) fn parent_link_names<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
) -> impl Iterator<Item = Name> + 'db {
    parent_link_fields(db, class).flat_map(|(field, _)| {
        let key = Name::concat(&[&field, "_id"]);
        [field, key]
    })
}

/// Returns the `<parent>_ptr` fields that the parent links of the model `class` add, each with the
/// parent model that it relates to. The key of each field is `<parent>_ptr_id`.
pub(super) fn parent_link_fields<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
) -> impl Iterator<Item = (Name, ClassType<'db>)> + 'db {
    parent_links(db, class)
        .iter()
        .map(|link| (Name::concat(&[&link.name, "_ptr"]), link.parent))
}

/// Returns the attribute `name` that a parent link adds to the model `class`, specialized with
/// `specialization`, or `None` if no parent link of `class` adds it.
///
/// A link adds `<parent>_ptr`, which reads as the parent model, and `<parent>_ptr_id`, which reads
/// as the parent's primary key. For `Ebook` below, `Ebook().book_ptr` has type `Book`, and
/// `Ebook().book_ptr_id` has type `str`:
/// ```py
/// class Book(models.Model):
///     isbn = models.CharField(max_length=13, primary_key=True)
///
/// class Ebook(Book):
///     pass
/// ```
///
/// Both attributes also accept `None`, the value of a child that has not been saved yet. When
/// Django saves the child, it saves the parent's row first and sets the link to it.
///
/// This covers only the links of `class` itself. The member lookup finds the links of a base class
/// on that base class, so a model also has the links of its parents.
pub(super) fn parent_link_member<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: StaticClassLiteral<'db>,
    specialization: Option<Specialization<'db>>,
    name: &str,
) -> Option<Type<'db>> {
    let (parent_name, is_id) = match name.strip_suffix("_ptr_id") {
        Some(parent_name) => (parent_name, true),
        None => (name.strip_suffix("_ptr")?, false),
    };
    let link = parent_links(db, class)
        .iter()
        .find(|link| link.name == parent_name)?;

    let instance = Type::instance(
        db,
        env,
        class.apply_optional_specialization(db, specialization),
    );
    let parent =
        Type::instance(db, env, link.parent).apply_optional_specialization(db, specialization);
    let (read_ty, write_ty) = if is_id {
        // The parent's `pk` property, and the values that it reads as.
        let pk = parent
            .class_member(db, env, "pk")
            .place
            .ignore_possibly_undefined()?;
        let read_ty = parent
            .member(db, env, "pk")
            .place
            .ignore_possibly_undefined()?;
        (read_ty, field_write_type(db, env, parent, pk, read_ty))
    } else {
        (parent, parent)
    };
    let write_ty = UnionType::from_elements(db, env, [write_ty, Type::none(db, env)]);
    Some(writable_property(db, env, instance, read_ty, write_ty))
}
