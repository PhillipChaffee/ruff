//! The models that relation fields refer to. A relation field names its target with a model class,
//! or with a string that Django resolves once all models are loaded.

use ruff_python_ast::{ExprCall, name::Name};
use ty_module_resolver::{KnownModule, ModuleName, file_to_module, resolve_module_confident};
use ty_python_core::{Program, ProgramFile, definition::Definition, semantic_index};

use crate::Db;
use crate::place::explicit_global_symbol;
use crate::types::{ClassBase, ClassType, StaticClassLiteral, Type, definition_expression_type};

use super::definitions::is_abstract_django_model;
use super::model_metadata;
use super::user_model::user_model_reference;

/// Returns the model that a relation field of the model `source` refers to, given `to`, the type of
/// the field's target argument, or `None` if `to` does not refer to a model.
///
/// The target can be a model class, or a string that names a model:
/// - `"self"` refers to `source`.
/// - `"app.Model"` refers to the model `Model` of the app with the label `app` (see [`app_model`]).
/// - A bare name such as `"Author"` refers to a model of the app that `source` belongs to. We look
///   it up in the module that defines `source`.
///
/// `source` is the concrete model that the field belongs to. Django creates a field of an abstract
/// model on each concrete model that inherits it, and resolves `"self"` and bare names for that
/// model.
pub(super) fn relation_target<'db>(
    db: &'db dyn Db,
    source: StaticClassLiteral<'db>,
    to: Type<'db>,
) -> Option<StaticClassLiteral<'db>> {
    let target = if let Some(literal) = to.as_string_literal() {
        let name = literal.value(db);
        if name == "self" {
            source
        } else if let Some((app, name)) = name.split_once('.') {
            return app_model(db, source.program_file(db).program(db), app, name);
        } else {
            module_class(db, source.program_file(db), name)?
        }
    } else {
        to.as_class_literal()?.as_static()?
    };
    target.is_django_model(db).then_some(target)
}

/// Returns the model `name` of the app with the label `app`, as in the reference `"app.Model"`, or
/// `None` if we cannot find it.
///
/// We do not read the project's settings to find its installed apps. Instead, we approximate an
/// app's label by its import name, and return the class `name` of the module `<app>.models` if that
/// class is a model. This finds the model of an app whose package is a top-level package with the
/// default label. It does not find the model of a nested app such as `project.authors`, whose
/// default label is `authors`, or of an app whose `AppConfig` sets a different label.
pub(super) fn app_model<'db>(
    db: &'db dyn Db,
    program: Program<'db>,
    app: &str,
    name: &str,
) -> Option<StaticClassLiteral<'db>> {
    let module = resolve_module_confident(
        db,
        program.resolver_environment(db),
        &ModuleName::new(&format!("{app}.models"))?,
    )?;
    let model = module_class(db, program.program_file(db, module.file(db)?), name)?;
    model.is_django_model(db).then_some(model)
}

/// Returns the class that the global symbol `name` of `file` refers to, if it is a class.
fn module_class<'db>(
    db: &'db dyn Db,
    file: ProgramFile<'db>,
    name: &str,
) -> Option<StaticClassLiteral<'db>> {
    explicit_global_symbol(db, semantic_index(db, file), name)
        .place
        .ignore_possibly_undefined()?
        .as_class_literal()?
        .as_static()
}

/// Returns the model whose database table stores the rows of the model `model`: `model` itself if
/// it is a concrete model, or the nearest concrete model in its MRO if it is a proxy model. Returns
/// `None` if no class in the MRO of `model` is a concrete model, for example if `model` is not a
/// model.
///
/// A proxy model shares the table of a concrete model, possibly through other proxy models. Here,
/// `Book` is the concrete model of both proxy models:
/// ```py
/// class Book(models.Model):
///     pass
///
/// class BookProxy(Book):
///     class Meta:
///         proxy = True
///
/// class BookProxyProxy(BookProxy):
///     class Meta:
///         proxy = True
/// ```
///
/// This does not check whether `model` itself is abstract. An abstract model has no table, and
/// Django rejects a relation to one. For an abstract model, this returns the nearest concrete model
/// in its MRO, if there is one.
///
/// Django's own abstract models, such as `AbstractUser`, are not concrete models either, although
/// `model_metadata` counts them as concrete (see [`is_abstract_django_model`]).
pub(super) fn concrete_model<'db>(
    db: &'db dyn Db,
    model: ClassType<'db>,
) -> Option<ClassType<'db>> {
    let metadata = |class: ClassType<'db>| {
        let class = class.static_class_literal(db)?;
        (class.is_django_model(db) && !is_abstract_django_model(db, class))
            .then(|| model_metadata(db, class))
    };
    // Besides other proxy models, a proxy model can inherit from abstract models without fields and
    // from classes that are not models, before its concrete model.
    model
        .iter_mro(db)
        .filter_map(ClassBase::into_class)
        .find(|base| metadata(*base).is_some_and(|base| !base.is_abstract && !base.is_proxy))
}

/// The kind of a relation field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
enum Kind {
    ForeignKey,
    OneToOne,
    ManyToMany,
}

/// A relation that a field creates from its model to a target model.
///
/// For example, `author` creates a foreign key relation whose target is `"Author"`:
/// ```py
/// class Book(models.Model):
///     author = models.ForeignKey("Author", on_delete=models.CASCADE)
/// ```
#[derive(Debug, Clone, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
pub(super) struct Relation<'db> {
    kind: Kind,
    /// The type of the target argument. [`relation_target`] resolves it to a model.
    /// For `settings.AUTH_USER_MODEL`, it is the user model class, if we know the user model.
    pub(super) to: Type<'db>,
    /// The `related_name` argument, if it is a string literal. It names the reverse accessor on
    /// the target model. As in Django, a name that ends with `+` is kept: it means that the
    /// target has no reverse accessor, but the relation still exists.
    ///
    /// `None` means that the argument is absent or that its value is not a string literal. Only
    /// in the first case does Django name the reverse accessor after the source model.
    related_name: Option<Name>,
    /// The type of the `through` argument of a many-to-many field, which names the model of the
    /// intermediate table, like `to` names the target. Without it, Django creates that model. It is
    /// always `None` for a foreign key or a one-to-one field.
    pub(super) through: Option<Type<'db>>,
}

impl<'db> Relation<'db> {
    /// Returns the relation that the field constructor call `call` in the definition `field`
    /// creates, or `None` if `call` does not construct a relation field.
    pub(super) fn from_call(
        db: &'db dyn Db,
        field: Definition<'db>,
        call: &ExprCall,
    ) -> Option<Self> {
        let class = definition_expression_type(db, field, &call.func)
            .as_class_literal()?
            .as_static()?;
        // A project's subclass of a relation field, such as
        // `class TrackedForeignKey(models.ForeignKey)`, creates the relation of its nearest
        // Django base class.
        let kind = class
            .iter_mro(db, None)
            .filter_map(ClassBase::into_class)
            .filter_map(|base| base.static_class_literal(db))
            .find_map(|base| {
                let kind = match base.name(db).as_str() {
                    "ForeignKey" => Kind::ForeignKey,
                    "OneToOneField" => Kind::OneToOne,
                    "ManyToManyField" => Kind::ManyToMany,
                    _ => return None,
                };
                file_to_module(db, base.program_file(db).resolver_file(db))?
                    .is_known(db, KnownModule::DjangoDbModelsFieldsRelated)
                    .then_some(kind)
            })?;
        let to_argument = call.arguments.find_argument_value("to", 0)?;
        // django-stubs gives `settings.AUTH_USER_MODEL` the type `Any`, so the user model that it
        // names comes from the project's settings.
        let to = user_model_reference(db, field, to_argument)
            .unwrap_or_else(|| definition_expression_type(db, field, to_argument));
        let related_name = call
            .arguments
            .find_keyword("related_name")
            .and_then(|keyword| {
                definition_expression_type(db, field, &keyword.value).as_string_literal()
            })
            .map(|name| Name::new(name.value(db)));
        // Only a many-to-many field names an intermediate model. The sixth positional argument of
        // a foreign key is `parent_link`.
        let through = match kind {
            Kind::ManyToMany => call
                .arguments
                .find_argument_value("through", 5)
                .map(|value| definition_expression_type(db, field, value)),
            Kind::ForeignKey | Kind::OneToOne => None,
        };
        Some(Self {
            kind,
            to,
            related_name,
            through,
        })
    }

    /// Returns whether the relation is a one-to-one relation, which a `OneToOneField` creates.
    pub(super) fn is_one_to_one(&self) -> bool {
        self.kind == Kind::OneToOne
    }
}
