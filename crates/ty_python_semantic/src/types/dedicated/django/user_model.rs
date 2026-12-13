//! The user model of a project, which the `AUTH_USER_MODEL` setting names, and the places where
//! django-stubs stands in for it with the type alias `_User`.

use ruff_python_ast as ast;
use ty_module_resolver::{KnownModule, file_to_module};
use ty_python_core::{
    Program, ProgramFile, definition::Definition, global_scope, place_table, use_def_map,
};

use crate::place::{DefinedPlace, Definedness, Place, known_module_symbol, place_from_bindings};
use crate::types::{StaticClassLiteral, Type, definition_expression_type};
use crate::{Db, ProgramEnvironment};

use super::relation_targets::app_model;
use super::settings::project_settings;

/// Returns the value of the `AUTH_USER_MODEL` setting of the project of `program`, which names the
/// user model as `"<app label>.<model>"`, if we can determine it without running any code.
///
/// The value must be a string literal that the settings module (see [`project_settings`]) always
/// assigns:
/// ```py
/// AUTH_USER_MODEL = "accounts.Member"
/// ```
///
/// Without such an assignment, the value is Django's default, `"auth.User"`. We only use the
/// settings module if we can see every setting that it defines, because it could otherwise set
/// `AUTH_USER_MODEL` in a way that we do not see.
///
/// We read the value that the setting is assigned at the end of the settings module, not a declared
/// type, so an annotation as in `AUTH_USER_MODEL: str = "accounts.Member"` does not hide it. If the
/// setting is assigned only under a condition, or assigned different strings in different
/// branches, we do not know the user model:
/// ```py
/// if DEBUG:
///     AUTH_USER_MODEL = "accounts.Member"
/// ```
///
/// A binding through a star import, as in `from .base import *`, is only always defined if the
/// imported module always defines the setting.
fn user_model_setting<'db>(db: &'db dyn Db, program: Program<'db>) -> Option<&'db str> {
    let project_settings = project_settings(db, program)?;
    if !project_settings.is_complete {
        return None;
    }
    let scope = global_scope(db, project_settings.file);
    let setting = match place_table(db, scope).symbol_id("AUTH_USER_MODEL") {
        Some(symbol) => {
            let bindings = use_def_map(db, scope).end_of_scope_symbol_bindings(symbol);
            place_from_bindings(db, &ProgramEnvironment::from_scope(scope), bindings).place
        }
        None => Place::Undefined,
    };
    match setting {
        Place::Undefined => Some("auth.User"),
        Place::Defined(DefinedPlace {
            ty,
            definedness: Definedness::AlwaysDefined,
            ..
        }) => Some(ty.as_string_literal()?.value(db)),
        Place::Defined(_) => None,
    }
}

/// Returns the user model of the project of `env`, which the `AUTH_USER_MODEL` setting names (see
/// [`user_model_setting`]), or `None` if we cannot determine it.
///
/// Django's default, `"auth.User"`, is the model `User` of `django.contrib.auth.models`. Any other
/// model is looked up with [`app_model`], like the target `"<app label>.<model>"` of a relation
/// field.
pub(super) fn user_model_class<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
) -> Option<StaticClassLiteral<'db>> {
    let program = env.program(db);
    match user_model_setting(db, program)? {
        "auth.User" => known_class(db, env, KnownModule::DjangoContribAuthModels, "User"),
        reference => {
            let (app, name) = reference.split_once('.')?;
            app_model(db, program, app, name)
        }
    }
}

/// Returns the class of the user model, if `expr`, an expression of `definition`, is
/// `settings.AUTH_USER_MODEL` and we know the user model (see [`user_model_class`]).
///
/// Relations to the user model are usually written this way, in a project and in the apps that it
/// installs:
/// ```py
/// from django.conf import settings
///
/// class Token(models.Model):
///     user = models.OneToOneField(settings.AUTH_USER_MODEL, on_delete=models.CASCADE)
/// ```
///
/// django-stubs gives every setting the type `Any`, so we recognize the expression itself: the
/// attribute `AUTH_USER_MODEL` of an instance of `LazySettings` from `django.conf`, which is the
/// class of `django.conf.settings`.
pub(super) fn user_model_reference<'db>(
    db: &'db dyn Db,
    definition: Definition<'db>,
    expr: &ast::Expr,
) -> Option<Type<'db>> {
    let ast::Expr::Attribute(attribute) = expr else {
        return None;
    };
    if attribute.attr.as_str() != "AUTH_USER_MODEL" {
        return None;
    }
    let env = ProgramEnvironment::from_definition(definition);
    let lazy_settings = known_class(db, &env, KnownModule::DjangoConf, "LazySettings")?;
    let settings_class = definition_expression_type(db, definition, &attribute.value)
        .nominal_class(db, &env)?
        .static_class_literal(db)?;
    if settings_class != lazy_settings {
        return None;
    }
    user_model_class(db, &env).map(Type::from)
}

/// Returns the type that the django-stubs type alias `name`, defined in `file`, denotes, if we
/// replace it.
///
/// `_User` in `django.contrib.auth.models` is the stubs' placeholder for the model named by the
/// `AUTH_USER_MODEL` setting. It is declared as `AbstractBaseUser` and used wherever Django
/// returns or takes the user model, such as `get_user_model()`, `HttpRequest.user` and `login()`.
/// The stubs expect a type checker to refine it. We use the model that the project's settings name
/// (see [`user_model_class`]). When we cannot determine that model, we keep the declaration. Every
/// user model is a subclass of `AbstractBaseUser`, so a parameter of type `_User` then accepts
/// any of them.
pub(in crate::types) fn type_alias_override<'db>(
    db: &'db dyn Db,
    file: ProgramFile<'db>,
    name: &str,
) -> Option<Type<'db>> {
    // This runs for every type alias, so check the name before resolving the module of `file`.
    if name != "_User" {
        return None;
    }
    if !file_to_module(db, file.resolver_file(db))
        .is_some_and(|module| module.is_known(db, KnownModule::DjangoContribAuthModels))
    {
        return None;
    }

    let env = ProgramEnvironment::from_file(file);
    let user_model = user_model_class(db, &env)?;
    Some(Type::instance(
        db,
        &env,
        user_model.default_specialization(db),
    ))
}

/// Returns the class `name` that the known module `module` defines, if it is a class statement.
fn known_class<'db>(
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
