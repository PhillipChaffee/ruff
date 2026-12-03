//! Relations between models: related models of relation fields and reverse accessors.

use ruff_python_ast::name::Name;
use ty_module_resolver::{ImportingFile, KnownModule, ModuleName, file_to_module, resolve_module};
use ty_python_core::{ProgramFile, place_table};

use crate::place::{global_symbol, known_module_symbol};
use crate::types::call::Binding;
use crate::types::{ClassBase, KnownClass, StaticClassLiteral, Type, UnionType};
use crate::{Db, ProgramEnvironment};

use super::fields::{Field, model_metadata, own_model_fields, specialized_field_type};
use super::project::project_models;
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

/// An attribute that a relation field adds to the model it refers to.
#[derive(Debug, Clone, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
struct ReverseAccessor<'db> {
    name: Name,
    ty: Type<'db>,
}

/// A relation to a model from a field of another model.
#[derive(Debug, Clone, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
pub(super) struct IncomingRelation<'db> {
    /// The model that declares or inherits the relation field.
    pub(super) source: StaticClassLiteral<'db>,
    /// The attribute that the relation adds to the model, if we synthesize one.
    accessor: Option<ReverseAccessor<'db>>,
    /// The name of the relation in queries, as in `Author.objects.filter(book__title="Dune")`, or
    /// `None` if the relation is hidden.
    pub(super) query_name: Option<Name>,
    /// Whether a row of the model has at most one related row of `source`.
    pub(super) is_one_to_one: bool,
}

/// The relations that the project's models have to a model.
#[derive(Debug, Clone, Default, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
pub(super) struct IncomingRelations<'db> {
    pub(super) relations: Box<[IncomingRelation<'db>]>,
    /// Whether we know the query names of every relation to the model. A relation whose related
    /// model we cannot resolve might refer to the model, and a name that contains the app label
    /// is unknown, because we do not know the app label of a model.
    pub(super) is_complete: bool,
}

/// Synthesize the reverse accessors of a model.
///
/// A `ForeignKey` adds a manager for the source model to the related model, and a
/// `OneToOneField` adds the source model instance. The default name is the lowercase name of the
/// source model, followed by `_set` for a `ForeignKey`:
/// ```py
/// class Author(models.Model):
///     pass
///
/// class Book(models.Model):
///     author = models.ForeignKey(Author, on_delete=models.CASCADE)
///
/// class Profile(models.Model):
///     author = models.OneToOneField(Author, on_delete=models.CASCADE)
///
/// # Author().book_set is a manager for Book; Author().profile has type Profile.
/// ```
///
/// We find the relation fields of the models in the module that defines the related model, and in
/// the project's `models` modules (see [`models_modules`]).
///
/// A member that the model or one of its base classes declares is not a reverse accessor.
/// Django's system checks reject a reverse accessor with the name of a field (fields.E302,
/// fields.E304). A reverse accessor that replaces a method, property or manager is not checked, and
/// at runtime it overwrites that member; we treat it as a mistake and keep the declared member.
/// The same holds for the `objects` manager that Django adds to a model without managers.
///
/// Looking up these names without the relations also keeps the common module-level queries from
/// depending on the models that the module defines after them:
/// ```py
/// Book.objects.all()
///
/// class Review(models.Model):
///     book = models.ForeignKey(Book, on_delete=models.CASCADE)
/// ```
/// Finding the relations to `Book` requires knowing whether `Review` is a model, which depends on
/// whether the statement `class Review` is reachable, and so on whether `Book.objects.all()`
/// returns.
pub(super) fn reverse_accessor<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
    name: &str,
) -> Option<Type<'db>> {
    if declares_member(db, class, name) || name == "objects" {
        return None;
    }
    incoming_relations(db, class)
        .relations
        .iter()
        .filter_map(|relation| relation.accessor.as_ref())
        .find(|accessor| accessor.name == name)
        .map(|accessor| accessor.ty)
}

/// Returns whether the body of `class` or of one of its base classes binds or declares `name`.
fn declares_member<'db>(db: &'db dyn Db, class: StaticClassLiteral<'db>, name: &str) -> bool {
    class
        .iter_mro(db, None)
        .filter_map(ClassBase::into_class)
        .filter_map(|base| base.static_class_literal(db))
        .any(|(base, _)| {
            place_table(db, base.body_scope(db))
                .symbol_by_name(name)
                .is_some_and(|symbol| symbol.is_bound() || symbol.is_declared())
        })
}

/// All relations that the project's models have to `class`.
///
/// A relation is named in queries by the `related_query_name` of its field, or else by its
/// `related_name`, or else by the lowercase name of the source model. This differs from the name
/// of the reverse accessor, which ends with `_set` by default for a `ForeignKey`:
/// ```py
/// class Book(models.Model):
///     author = models.ForeignKey(Author, on_delete=models.CASCADE)
///
/// Author().book_set  # the reverse accessor
/// Author.objects.filter(book__title="Dune")  # the query name
/// ```
#[salsa::tracked(returns(ref), cycle_initial=|_, _, _, _| IncomingRelations::default(), heap_size=ruff_memory_usage::heap_size)]
pub(super) fn incoming_relations<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
) -> IncomingRelations<'db> {
    let file = class.body_scope(db).program_file(db);
    let env = ProgramEnvironment::from_file(file);
    let target = Type::instance(db, &env, class.default_specialization(db));

    let sources = project_models(db, file)
        // Abstract models have no table, so nothing can refer to their rows.
        .filter(|source| !model_metadata(db, *source).is_abstract);

    let mut relations = Vec::new();
    let mut is_complete = true;
    for source in sources {
        let source_name = source.name(db).to_lowercase();
        let source_ty = Type::instance(db, &env, source.default_specialization(db));

        // The fields of the model itself, and the ones it inherits from abstract models.
        let declaring_classes = source
            .iter_mro(db, None)
            .filter_map(ClassBase::into_class)
            .filter_map(|base| base.static_class_literal(db))
            .map(|(base, _)| base)
            .filter(|base| {
                *base == source || (is_model(db, *base) && model_metadata(db, *base).is_abstract)
            });
        for declaring in declaring_classes {
            for field in own_model_fields(db, declaring) {
                let Some((field_class, _)) = field
                    .ty
                    .nominal_class(db, &env)
                    .and_then(|field_class| field_class.static_class_literal(db))
                else {
                    continue;
                };
                if !is_foreign_key(db, field_class) {
                    continue;
                }
                let Some(related) = related_model(db, &env, declaring, source, field) else {
                    // An unresolved reference such as `"library.Book"` might name `class`.
                    if field
                        .to
                        .and_then(Type::as_string_literal)
                        .is_some_and(|reference| {
                            let reference = reference.value(db);
                            let model_name = reference
                                .rsplit_once('.')
                                .map_or(reference, |(_, name)| name);
                            model_name.eq_ignore_ascii_case(class.name(db))
                        })
                    {
                        is_complete = false;
                    }
                    continue;
                };
                if related != target {
                    continue;
                }

                let is_one_to_one = inherits_from(db, field_class, KnownClass::DjangoOneToOneField);
                let metadata = &field.metadata;
                // A name that ends with `+` hides the relation. We do not know the app label of a
                // model.
                let substitute = |name: &str| {
                    if name.contains("%(app_label)s") {
                        None
                    } else {
                        Some(name.replace("%(class)s", &source_name))
                    }
                };
                let related_name = metadata.related_name.as_deref();
                let query_name = match metadata.related_query_name.as_deref().or(related_name) {
                    Some(name) if name.ends_with('+') => None,
                    Some(name) => {
                        let name = substitute(name);
                        is_complete &= name.is_some();
                        name
                    }
                    None => Some(source_name.clone()),
                };
                let accessor_name = match related_name {
                    Some(name) if name.ends_with('+') => None,
                    Some(name) => substitute(name),
                    None if is_one_to_one => Some(source_name.clone()),
                    None => Some(format!("{source_name}_set")),
                };
                let accessor_ty = if is_one_to_one {
                    Some(source_ty)
                } else {
                    related_manager(db, &env, source_ty)
                };
                let accessor = accessor_name
                    .zip(accessor_ty)
                    .map(|(name, ty)| ReverseAccessor {
                        name: Name::new(name),
                        ty,
                    });
                relations.push(IncomingRelation {
                    source,
                    accessor,
                    query_name: query_name.map(Name::new),
                    is_one_to_one,
                });
            }
        }
    }
    IncomingRelations {
        relations: relations.into_boxed_slice(),
        is_complete,
    }
}

/// Return the type of the manager that a `ForeignKey` adds to its related model.
fn related_manager<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    model: Type<'db>,
) -> Option<Type<'db>> {
    let manager = known_module_symbol(
        db,
        env,
        KnownModule::DjangoDbModelsFieldsRelatedDescriptors,
        "RelatedManager",
    )
    .place
    .ignore_possibly_undefined()?
    .as_class_literal()?
    .as_static()?;
    let generic_context = manager.generic_context(db)?;
    (generic_context.len(db) == 2).then(|| {
        Type::instance(
            db,
            env,
            manager.apply_specialization(db, |generic_context| {
                generic_context.specialize_partial(db, [Some(model), None])
            }),
        )
    })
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

/// Return the model that a relation field of `model` refers to. `declaring` is the class whose
/// body declares the field: `model` itself or one of its abstract base classes.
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
    declaring: StaticClassLiteral<'db>,
    model: StaticClassLiteral<'db>,
    field: &Field<'db>,
) -> Option<Type<'db>> {
    let to = field.to?;
    let related = match to.as_string_literal() {
        Some(reference) if reference.value(db) == "self" => {
            return Some(Type::instance(db, env, model.default_specialization(db)));
        }
        Some(reference) => {
            let file = declaring.body_scope(db).program_file(db);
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
    let model = related_model(db, env, class, class, field)?;
    let value = if field.metadata.null {
        UnionType::from_two_elements(db, env, model, Type::none(db, env))
    } else {
        model
    };
    specialized_field_type(db, env, field_class, value, value)
}
