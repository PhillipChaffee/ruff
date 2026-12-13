//! The exception classes that Django creates for each model.

use ruff_python_ast::name::Name;

use crate::types::class::{DynamicClassAnchor, DynamicClassLiteral};
use crate::types::{KnownClass, StaticClassLiteral, Type};
use crate::{Db, ProgramEnvironment};

use super::model_metadata;

/// Returns the exception class `name`, one of `DoesNotExist`, `MultipleObjectsReturned` and
/// `NotUpdated`, that Django creates for the model `class`.
///
/// Returns `None`, which keeps the declaration on `Model`, for an abstract model, and if the
/// exception of a concrete parent cannot be found or `Model` does not declare `name` as a
/// `type[...]`.
///
/// Django creates these classes for every model that is not abstract. They inherit from the
/// exceptions of the model's concrete parents, or, for a model without one, from the exceptions
/// that the stubs declare on `Model`: `ObjectDoesNotExist`, `MultipleObjectsReturned` and
/// `ObjectNotUpdated` in `django.core.exceptions`.
/// ```py
/// class Book(models.Model): ...
/// class Ebook(Book): ...
///
/// # Ebook.DoesNotExist is a subclass of Book.DoesNotExist, which is a subclass of
/// # ObjectDoesNotExist.
/// ```
///
/// The stubs declare the attributes on `Model`, as `type[ObjectDoesNotExist]` and so on. With a
/// class for each model, `except Book.DoesNotExist` does not also catch the exception of another
/// model. An abstract model keeps the declarations on `Model`.
pub(super) fn model_exception<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: StaticClassLiteral<'db>,
    name: &str,
) -> Option<Type<'db>> {
    if model_metadata(db, class).is_abstract {
        return None;
    }

    let parent_exceptions: Box<[Type<'db>]> = class
        .explicit_bases(db)
        .iter()
        .filter(|base| {
            base.to_class_type(db)
                .and_then(|base| base.static_class_literal(db))
                .is_some_and(|base| {
                    base.is_django_model(db) && !model_metadata(db, base).is_abstract
                })
        })
        .map(|base| base.member(db, env, name).place.ignore_possibly_undefined())
        .collect::<Option<_>>()?;
    let explicit_bases = if parent_exceptions.is_empty() {
        let Type::SubclassOf(declared) = KnownClass::DjangoModel
            .to_class_literal(db, env)
            .member(db, env, name)
            .place
            .ignore_possibly_undefined()?
        else {
            return None;
        };
        Box::new([Type::from(declared.subclass_of().into_class(db, env)?)])
    } else {
        parent_exceptions
    };

    Some(Type::from(DynamicClassLiteral::new(
        db,
        Name::new(name),
        DynamicClassAnchor::Implicit {
            owner: class,
            explicit_bases,
        },
        Box::default(),
        false,
        None,
    )))
}
