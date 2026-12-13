//! Narrowing of a nullable foreign key by a check on its ID attribute.

use crate::types::{ClassBase, KnownClass, Type};
use crate::{Db, ProgramEnvironment};

use super::{is_field_type, own_model_fields};

/// Returns whether `attribute` is the ID attribute of a nullable foreign key of the model that
/// `instance` is an instance of.
///
/// Code often checks the ID of a nullable foreign key instead of the foreign key itself, because
/// that needs no database query:
/// ```py
/// class Book(models.Model):
///     shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)
///
/// def _(book: Book):
///     if book.shelf_id is not None:
///         book.shelf  # Shelf, not Shelf | None
/// ```
///
/// While the ID is set, reading `book.shelf` either returns the related object or raises
/// `Shelf.DoesNotExist`; it never returns `None`. Assigning a different ID clears the cached
/// related object, so `book.shelf` then loads the object with the new ID. Narrowing uses this
/// function to narrow `book.shelf` when a check proves that `book.shelf_id` is set.
/// `OneToOneField` is a subclass of `ForeignKey`, so it is included.
///
/// The name rule (`<name>_id` is the ID of the field `<name>`) must agree with
/// [`ty_python_core::place::id_attribute_companion_place`], which picks the place to narrow.
pub(in crate::types) fn is_nullable_foreign_key_id<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    instance: Type<'db>,
    attribute: &str,
) -> bool {
    let Some(field_name) = attribute
        .strip_suffix("_id")
        .filter(|name| !name.is_empty())
    else {
        return false;
    };
    // In a model method, the type of an unannotated `self` is a type variable. Its class is its
    // upper bound, the model.
    let Some(model) = instance.nominal_class(db, env) else {
        return false;
    };
    if !model
        .static_class_literal(db)
        .is_some_and(|class| class.is_django_model(db))
    {
        return false;
    }
    // `book.shelf` reads the first field named `shelf` in the model's MRO. Django creates
    // `shelf_id` only for a field of a model, and ignores a field on a plain mixin class.
    model
        .iter_mro(db)
        .filter_map(ClassBase::into_class)
        .take_while(|base| !base.is_known(db, KnownClass::DjangoModel))
        .find_map(|base| {
            let class = base
                .static_class_literal(db)
                .filter(|class| class.is_django_model(db))?;
            let field = own_model_fields(db, class)
                .iter()
                .find(|field| field.name == field_name)?;
            Some((base, field))
        })
        .is_some_and(|(base, field)| {
            // The type of a non-nullable foreign key has no `None` to remove.
            field.metadata.null
                && is_field_type(
                    db,
                    env,
                    base.specialize_type(db, field.ty),
                    KnownClass::DjangoForeignKey,
                )
        })
}
