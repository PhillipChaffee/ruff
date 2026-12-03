//! Relations between models: related models of relation fields.

use ty_module_resolver::{ImportingFile, ModuleName, file_to_module, resolve_module};
use ty_python_core::ProgramFile;

use crate::place::global_symbol;
use crate::types::call::Binding;
use crate::types::{KnownClass, StaticClassLiteral, Type, UnionType};
use crate::{Db, ProgramEnvironment};

use super::fields::{Field, own_model_fields, specialized_field_type};
use super::{inherits_from, is_model};

/// Returns whether `class` is Django's `ForeignKey` or one of its subclasses.
///
/// `OneToOneField` is a subclass of `ForeignKey`, and so is a user-defined relation field:
/// ```py
/// class TrackedForeignKey(models.ForeignKey): ...
/// ```
pub(in crate::types) fn is_foreign_key<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
) -> bool {
    inherits_from(db, class, KnownClass::DjangoForeignKey)
}

/// django-stubs annotates `ForeignKey.__init__`'s `to` parameter as `type[Model] | str`.
/// Use the supplied model class to fill missing read and write types on the descriptor.
pub(in crate::types) fn foreign_key_model_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    binding: &Binding<'db>,
) -> Option<Type<'db>> {
    let to = binding.parameter_type_by_name(db, "to", false).ok()??;
    let null = binding.parameter_type_by_name(db, "null", false).ok()?;
    let is_nullable = null.and_then(Type::as_bool_literal) == Some(true);
    let model = match to.to_instance_approximation(db, env) {
        Some(model) => model,
        // A string reference such as `ForeignKey("Author", null=True)`. We do not resolve
        // the string to a model, but the field is still nullable: use `Any | None` so that
        // `None` is not lost from the field's type.
        None if is_nullable && to.as_string_literal().is_some() => Type::any(),
        None => return None,
    };
    Some(if is_nullable {
        UnionType::from_two_elements(db, env, model, Type::none(db, env))
    } else {
        model
    })
}

/// Return the model that a relation field of `model` refers to.
///
/// The related model is the first argument of the field construction. It can be a class, the
/// name of a model in the same module, or `"self"` for the model that declares the field:
/// ```py
/// class Book(models.Model):
///     author = models.ForeignKey("Author", on_delete=models.CASCADE)
///     sequel = models.ForeignKey("self", null=True, on_delete=models.SET_NULL)
/// ```
///
/// A reference with an app label, such as `"library.Author"`, names a model of another app.
fn related_model<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    model: StaticClassLiteral<'db>,
    field: &Field<'db>,
) -> Option<Type<'db>> {
    let to = field.to?;
    let related = match to.as_string_literal() {
        Some(reference) if reference.value(db) == "self" => {
            return Some(Type::instance(db, env, model.default_specialization(db)));
        }
        Some(reference) => {
            let file = model.body_scope(db).program_file(db);
            match reference.value(db).split_once('.') {
                Some((app_label, name)) => app_model_symbol(db, env, file, app_label, name)?,
                None => global_symbol(db, file, reference.value(db))
                    .place
                    .ignore_possibly_undefined()?,
            }
        }
        None => to,
    }
    .to_instance_approximation(db, env)?;

    let (related_class, _) = related.nominal_class(db, env)?.static_class_literal(db)?;
    is_model(db, related_class).then_some(related)
}

/// Look up `name` in the `models` module of the app with the label `app_label`, for a reference
/// such as `"library.Author"` in `file`.
///
/// An app's label is by default the last component of its package name, and its models are
/// importable from the `models` module of that package. We do not read the project's settings to
/// find the installed apps. Instead, we look for a package named `app_label` next to each package
/// that contains `file`, starting with the innermost. For a reference in `shop/reviews/models.py`,
/// we try `shop.reviews.library.models`, `shop.library.models` and then `library.models`.
///
/// An app that sets a different label in its `AppConfig` is not found.
fn app_model_symbol<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    file: ProgramFile<'db>,
    app_label: &str,
    name: &str,
) -> Option<Type<'db>> {
    let models = ModuleName::from_components([app_label, "models"])?;
    let importing_file = ImportingFile::File(file.file(db), env.resolver_environment(db));
    let containing_packages = file_to_module(db, file.resolver_file(db))?
        .name(db)
        .ancestors()
        .skip(1);

    containing_packages
        .map(|mut package| {
            package.extend(&models);
            package
        })
        .chain(std::iter::once(models.clone()))
        .find_map(|candidate| {
            let module = resolve_module(db, importing_file, &candidate)?.file(db)?;
            global_symbol(db, ProgramFile::new(db, module, env.program(db)), name)
                .place
                .ignore_possibly_undefined()
        })
}

/// Return a more precise type for the relation field `name` of the model `class`, if the stubs
/// could not determine its related model.
///
/// `ty` is the type of the field according to the stubs. django-stubs infers the related model
/// from the type arguments of the field class, which are unknown for a string reference and do
/// not exist for a subclass that is not generic:
/// ```py
/// class TrackedForeignKey(models.ForeignKey): ...
///
/// class Book(models.Model):
///     author = models.ForeignKey("Author", on_delete=models.CASCADE)
///     editor = TrackedForeignKey(Author, on_delete=models.CASCADE)
/// ```
///
/// Both fields get the type `ForeignKey[Author, Author]`.
pub(in crate::types) fn refined_field_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: StaticClassLiteral<'db>,
    name: &str,
    ty: Type<'db>,
) -> Option<Type<'db>> {
    let (field_class, specialization) = ty.nominal_class(db, env)?.static_class_literal(db)?;
    // A related model that the stubs or the constructor already determined takes precedence.
    if specialization.is_some_and(|specialization| {
        specialization.types(db).iter().any(|ty| {
            !ty.filter_union(db, env, |element| !element.is_none(db))
                .is_dynamic()
        })
    }) || !is_foreign_key(db, field_class)
        || !is_model(db, class)
    {
        return None;
    }

    let field = own_model_fields(db, class)
        .iter()
        .find(|field| field.name == name)?;
    let model = related_model(db, env, class, field)?;
    let value = if field.metadata.null {
        UnionType::from_two_elements(db, env, model, Type::none(db, env))
    } else {
        model
    };
    specialized_field_type(db, env, field_class, value, value)
}
