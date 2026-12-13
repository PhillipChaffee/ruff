//! Smaller pieces of Django behavior, and of libraries built on Django: models looked up by name
//! with `apps.get_model()`, the nested `Meta` class of Django REST framework serializers, and model
//! attributes that other libraries set up with `contribute_to_class()`.

use ty_module_resolver::KnownModule;
use ty_python_core::ProgramFile;

use crate::place::known_module_symbol;
use crate::types::call::Binding;
use crate::types::{ClassBase, StaticClassLiteral, SubclassOfType, Type};
use crate::{Db, ProgramEnvironment};

use super::definitions::is_defined_in_django;
use super::relation_targets::app_model;

/// Returns whether `class` is a Django REST framework serializer, a subclass of `BaseSerializer`.
///
/// Like a model or a model form, a serializer is configured through a nested `Meta` class, which a
/// subclass can replace with an unrelated one:
/// ```py
/// class BookSerializer(serializers.ModelSerializer[Book]):
///     class Meta:
///         model = Book
///         fields = ["title"]
///
/// class FullBookSerializer(BookSerializer):
///     class Meta:
///         model = Book
///         fields = "__all__"
/// ```
pub(in crate::types) fn is_drf_serializer<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
) -> bool {
    let env = ProgramEnvironment::from_scope(class.body_scope(db));
    let Some(base_serializer) = known_module_class(
        db,
        &env,
        KnownModule::RestFrameworkSerializers,
        "BaseSerializer",
    ) else {
        return false;
    };
    class
        .iter_mro(db, None)
        .filter_map(ClassBase::into_class)
        .any(|base| base.static_class_literal(db) == Some(base_serializer))
}

/// Returns the type of a call to `get_model()` on the app registry `registry`, whose matched
/// overload is `binding`, if its arguments name a model of the project with string literals.
/// `call_site` is the file that contains the call.
///
/// The stubs return `type[Any]`. The model can be named by the app label and the model name, or by
/// both in one string:
/// ```py
/// reveal_type(apps.get_model("library", "Book"))  # type[Book]
/// reveal_type(apps.get_model("library.Book"))  # type[Book]
/// ```
///
/// We find the model with [`app_model`], which approximates the app label by the app's import name.
///
/// The registry that a migration receives holds historical models, which can differ from the
/// models in the source code. Returns `None` for such a registry: when `registry` is not an
/// instance of Django's `Apps` class itself, as for a `StateApps`, or when `call_site` is in a
/// `migrations` package (see [`is_in_migrations_package`]).
pub(in crate::types) fn get_model_return_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    call_site: ProgramFile<'db>,
    registry: Type<'db>,
    binding: &Binding<'db>,
) -> Option<Type<'db>> {
    let registry = registry.nominal_class(db, env)?.static_class_literal(db)?;
    if Some(registry) != known_module_class(db, env, KnownModule::DjangoAppsRegistry, "Apps")
        || is_in_migrations_package(db, call_site)
    {
        return None;
    }

    let app_label = binding
        .parameter_type_by_name(db, "app_label", false)
        .ok()??
        .as_string_literal()?
        .value(db);
    // Without a model name, or with `None`, Django splits `"<app label>.<model>"` at the dot.
    let (app_label, model_name) = match binding
        .parameter_type_by_name(db, "model_name", false)
        .ok()?
    {
        Some(model_name) if !model_name.is_none(db) => {
            (app_label, model_name.as_string_literal()?.value(db))
        }
        _ => app_label.split_once('.')?,
    };
    let model = app_model(db, env.program(db), app_label, model_name)?;
    Some(SubclassOfType::from(
        db,
        env,
        model.default_specialization(db),
    ))
}

/// Returns whether `file` is in a directory named `migrations`.
///
/// Django imports an app's migrations from its `migrations` package and passes each `RunPython`
/// function a `StateApps` registry. The stubs let the function declare the registry as `Apps`:
/// ```py
/// def forwards(apps: Apps, schema_editor: BaseDatabaseSchemaEditor) -> None:
///     Book = apps.get_model("library", "Book")  # the historical model
/// ```
///
/// A migration's file name, such as `0001_initial.py`, is not a valid module name, so we check the
/// directories of its path instead of its module name. This also counts the directories above the
/// project, which can only make us keep the declared type of more `get_model()` calls.
fn is_in_migrations_package<'db>(db: &'db dyn Db, file: ProgramFile<'db>) -> bool {
    file.file(db).path(db).as_system_path().is_some_and(|path| {
        path.components()
            .any(|component| component.as_str() == "migrations")
    })
}

/// Returns the class `name` that the known module `module` defines, or `None` if the module does
/// not resolve or `name` is not a class in it.
fn known_module_class<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    module: KnownModule,
    name: &str,
) -> Option<StaticClassLiteral<'db>> {
    known_module_symbol(db, env, module, name)
        .place
        .ignore_possibly_undefined()?
        .as_class_literal()?
        .as_static()
}

/// Returns `Any` for a class attribute of a model whose value `ty` is an object from outside Django
/// that has a `contribute_to_class()` method, or `None` for any other attribute.
///
/// When Django creates a model class, `ModelBase.add_to_class()` calls `contribute_to_class(cls,
/// name)` on each attribute that is not a class and has that method, and the method decides what
/// the attribute becomes. django-simple-history, for example, installs a manager this way:
/// ```py
/// class Book(models.Model):
///     history = HistoricalRecords()
/// ```
///
/// Here `Book.history` is a manager, not a `HistoricalRecords`. We cannot know what the method
/// installs without running it, so the attribute is `Any`. Django finds the method with
/// `hasattr()`, so an object whose class defines `__getattr__` counts too.
///
/// Django's own fields and managers also have the method. The stubs declare their types, so this
/// does not apply when any class in the MRO of `ty` is one of Django's own classes. A project class
/// that derives from a Django class keeps its type, even when it overrides the method.
pub(super) fn contributed_attribute_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    ty: Type<'db>,
) -> Option<Type<'db>> {
    // Most attributes of a model are Django's fields and managers, so check for Django's classes
    // before looking the method up.
    let comes_from_django = ty
        .nominal_class(db, env)?
        .iter_mro(db)
        .filter_map(ClassBase::into_class)
        .filter_map(|base| base.static_class_literal(db))
        .any(|base| is_defined_in_django(db, base));
    if comes_from_django {
        return None;
    }
    ty.member(db, env, "contribute_to_class")
        .place
        .ignore_possibly_undefined()?;
    Some(Type::any())
}
