//! Whether a class is one of Django's own classes.

use ty_module_resolver::file_to_module;

use crate::Db;
use crate::types::StaticClassLiteral;

use super::own_meta;

/// Returns whether `class` is defined in a module of the `django` package.
///
/// Django support treats a project's subclass of a Django class differently from Django's own
/// classes. django-stubs declares the types of Django's own classes, so those are used as they are.
/// A project's subclass can change what Django does with it, for example by overriding a field's
/// conversion methods, so it is inspected for such changes.
pub(super) fn is_defined_in_django<'db>(db: &'db dyn Db, class: StaticClassLiteral<'db>) -> bool {
    file_to_module(db, class.program_file(db).resolver_file(db))
        .is_some_and(|module| module.name(db).first_component() == "django")
}

/// Returns whether the model `class` is one of Django's own abstract models, such as
/// `AbstractUser`.
///
/// Django's abstract models set `abstract = True` in their `Meta`, but django-stubs declares the
/// option without a value, as `abstract: ClassVar[bool]`, so `model_metadata` counts them as
/// concrete models.
///
/// This relies on django-stubs giving a `Meta` class only to Django's abstract models
/// (`AbstractBaseUser`, `PermissionsMixin`, `AbstractUser` and `AbstractBaseSession`): a model
/// that Django defines is abstract if its class body has its own `Meta`.
pub(super) fn is_abstract_django_model<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
) -> bool {
    is_defined_in_django(db, class) && own_meta(db, class).is_some()
}
