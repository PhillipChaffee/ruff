//! Support for Django models, managers and querysets, as typed by django-stubs.
//!
//! The members that Django creates at runtime are synthesized by [`synthesized_member`].

use ty_module_resolver::file_to_module;
use ty_python_core::ProgramFile;

use crate::types::{ClassBase, KnownClass, Specialization, StaticClassLiteral, Type};
use crate::{Db, ProgramEnvironment};

mod fields;
mod managers;
mod model;
mod project;
mod relations;

pub(in crate::types) use fields::{
    is_nullable_field_instance, is_renamed_field, nullable_field_type,
};
use fields::{model_field_type, renamed_field};
pub(in crate::types) use managers::from_queryset_return_type;
use managers::{
    ModelKeywords, bound_manager, inherited_manager, manager_queryset_method,
    model_keywords_method, related_manager_member,
};
pub(in crate::types) use model::synthesized_member_names;
use model::{
    date_navigation_method, display_method, foreign_key_id_member, init_method, model_exception,
    parent_link_member, primary_key_member,
};
use relations::reverse_accessor;
pub(in crate::types) use relations::{foreign_key_model_type, is_foreign_key};

/// Returns whether `class` is the known class `known` or a subclass of it.
fn inherits_from<'db>(db: &'db dyn Db, class: StaticClassLiteral<'db>, known: KnownClass) -> bool {
    class
        .iter_mro(db, None)
        .filter_map(ClassBase::into_class)
        .any(|base| base.is_known(db, known))
}

/// Returns whether `file` is a module of the `django` package, so that what it defines is
/// Django's own rather than a project's subclass or override.
fn is_django_file<'db>(db: &'db dyn Db, file: ProgramFile<'db>) -> bool {
    file_to_module(db, file.resolver_file(db))
        .is_some_and(|module| module.name(db).first_component() == "django")
}

/// Returns whether `class` is a subclass of Django's `Model`.
///
/// This is cached, because every member lookup on every class asks it before anything else.
#[salsa::tracked(returns(copy), cycle_initial=|_, _, _, _| false, heap_size=ruff_memory_usage::heap_size)]
pub(in crate::types) fn is_model<'db>(db: &'db dyn Db, class: StaticClassLiteral<'db>) -> bool {
    class
        .iter_mro(db, None)
        .skip(1)
        .filter_map(ClassBase::into_class)
        .any(|base| base.is_known(db, KnownClass::DjangoModel))
}

/// Provides synthesized attributes and methods for Django models.
pub(in crate::types) fn synthesized_member<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: StaticClassLiteral<'db>,
    specialization: Option<Specialization<'db>>,
    name: &str,
) -> Option<Type<'db>> {
    if class.is_known(db, KnownClass::DjangoBaseManager) {
        return manager_queryset_method(db, env, specialization?, name);
    }
    if let Some(member) = related_manager_member(db, env, class, specialization, name) {
        return Some(member);
    }

    if name == "__init__" && is_model(db, class) {
        return init_method(db, env, class, specialization);
    }
    // Django does not create other members with a private name.
    if name.starts_with('_') || !is_model(db, class) {
        return None;
    }
    // A quick filter on the name of the members that depend on the fields of the model. A reverse
    // accessor can have any name.
    if !(matches!(
        name,
        "id" | "pk" | "DoesNotExist" | "MultipleObjectsReturned"
    ) || name.ends_with("_id")
        || name.ends_with("_ptr")
        || name.starts_with("get_") && name.ends_with("_display")
        || name.starts_with("get_next_by_")
        || name.starts_with("get_previous_by_"))
    {
        return renamed_field(db, class, specialization, name)
            .or_else(|| inherited_manager(db, env, class, name))
            .or_else(|| reverse_accessor(db, class, name));
    }
    match name {
        "DoesNotExist" | "MultipleObjectsReturned" => model_exception(db, env, class, name),
        "id" | "pk" => primary_key_member(db, env, class, specialization, name),
        _ => display_method(db, env, class, specialization, name)
            .or_else(|| date_navigation_method(db, env, class, specialization, name))
            .or_else(|| foreign_key_id_member(db, env, class, specialization, name))
            .or_else(|| parent_link_member(db, env, class, specialization, name))
            .or_else(|| reverse_accessor(db, class, name)),
    }
}

/// Return a more precise type for the member `name` of the class `class`, specialized with
/// `specialization`, whose type according to the stubs is `ty`: a field that converts its values,
/// a relation field whose related model the stubs could not determine, a manager that is not yet
/// bound to its model, or the `create()` and `update()` methods of a manager or queryset.
pub(in crate::types) fn refined_class_member<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: StaticClassLiteral<'db>,
    specialization: Option<Specialization<'db>>,
    name: &str,
    ty: Type<'db>,
) -> Option<Type<'db>> {
    if let Some(keywords) = ModelKeywords::of_method(name)
        && let Some(method) = model_keywords_method(db, env, class, specialization, ty, keywords)
    {
        return Some(method);
    }
    if !is_model(db, class) {
        return None;
    }
    model_field_type(db, env, class, name, ty).or_else(|| bound_manager(db, env, class, ty))
}
