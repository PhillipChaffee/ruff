//! Field paths such as `author__name`, which name a field of a model or, through relations, of
//! another model.

use ruff_python_ast::name::Name;
use ty_module_resolver::{SearchPath, file_to_module};

use crate::types::{ClassBase, KnownClass, StaticClassLiteral, Type, UnionType};
use crate::{Db, ProgramEnvironment};

use super::inheritance::parent_link_fields;
use super::relation_targets::relation_target;
use super::{field_owner, is_field_type, own_model_fields};

/// The separator between the names of a path, as in `author__name`.
pub(super) const LOOKUP_SEP: &str = "__";

/// What a name of a model refers to in a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
pub(super) enum ModelNameKind<'db> {
    /// A field that holds a value, such as `title`, `author_id` or `pk`. A name that follows it in
    /// a path is a transform or a lookup, such as `length` in `title__length`.
    Field,
    /// A relation field of the model: a foreign key, a one-to-one field, a many-to-many field, or
    /// the link `<parent>_ptr` to a parent in multi-table inheritance. `related` is the related
    /// model, or `None` if we cannot resolve it.
    ForwardRelation {
        related: Option<StaticClassLiteral<'db>>,
        null: bool,
        is_many: bool,
    },
}

/// A name that a path can use on a model, such as `author` or `author_id`, and what it refers to.
#[derive(Debug, Clone, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
struct ModelName<'db> {
    name: Name,
    kind: ModelNameKind<'db>,
}

/// The names that a path can use on a model.
#[derive(Debug, Clone, Default, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
struct ModelNames<'db> {
    names: Box<[ModelName<'db>]>,
    /// Whether we see every name of the model, apart from the relations from other models.
    /// Otherwise, a name that is not in `names` can be another name that Django accepts.
    is_complete: bool,
}

impl<'db> ModelNames<'db> {
    fn get(&self, name: &str) -> Option<ModelNameKind<'db>> {
        self.names
            .iter()
            .find(|model_name| model_name.name == name)
            .map(|model_name| model_name.kind)
    }
}

/// Returns whether `class` is defined in the project, rather than in an installed package.
fn is_first_party<'db>(db: &'db dyn Db, class: StaticClassLiteral<'db>) -> bool {
    file_to_module(db, class.program_file(db).resolver_file(db))
        .and_then(|module| module.search_path(db))
        .is_some_and(SearchPath::is_first_party)
}

/// The names that a path can use on the model `model`: its fields and the fields that it
/// inherits, the attribute `<field>_id` of each foreign key, the links to its parents in
/// multi-table inheritance, `pk`, and `id` unless a field is the primary key.
///
/// The relations from other models to `model` are not among the names, because we do not see
/// them, although Django accepts their names too. Apart from those, we only claim to see every
/// name of a model that the project defines, with only project models between it and `Model`. A
/// package can add names to its models that its stubs do not declare.
#[salsa::tracked(
    returns(ref),
    cycle_initial=|_, _, _, _| ModelNames::default(),
    heap_size=ruff_memory_usage::heap_size,
)]
fn model_names<'db>(db: &'db dyn Db, model: StaticClassLiteral<'db>) -> ModelNames<'db> {
    let env = ProgramEnvironment::from_scope(model.body_scope(db));
    let mut names = vec![ModelName {
        name: Name::new_static("pk"),
        kind: ModelNameKind::Field,
    }];
    let mut is_complete = true;
    let mut has_primary_key = false;

    let bases = model
        .iter_mro(db, None)
        .filter_map(ClassBase::into_class)
        .filter_map(|base| base.static_class_literal(db));
    for base in bases {
        // Django ignores the fields of a base class that is not a model.
        if !base.is_django_model(db) {
            continue;
        }
        is_complete &= is_first_party(db, base);

        for field in own_model_fields(db, base) {
            has_primary_key |= field.metadata.primary_key;
            let Some(relation) = field.relation.as_deref() else {
                names.push(ModelName {
                    name: field.name.clone(),
                    kind: ModelNameKind::Field,
                });
                continue;
            };
            // Django resolves the target of a field that it copies from an abstract base for the
            // model that has the copy.
            let source = field_owner(db, model, None, base, field)
                .and_then(|owner| owner.static_class_literal(db))
                .unwrap_or(base);
            let is_many = is_field_type(db, &env, field.ty, KnownClass::DjangoManyToManyField);
            names.push(ModelName {
                name: field.name.clone(),
                kind: ModelNameKind::ForwardRelation {
                    related: relation_target(db, source, relation.to),
                    null: field.metadata.null,
                    is_many,
                },
            });
            if !is_many {
                names.push(ModelName {
                    name: Name::concat(&[&field.name, "_id"]),
                    kind: ModelNameKind::Field,
                });
            }
        }

        // The links to the parents of `base`, which `model` inherits, and their keys.
        for (link, parent) in parent_link_fields(db, base) {
            names.push(ModelName {
                name: Name::concat(&[&link, "_id"]),
                kind: ModelNameKind::Field,
            });
            names.push(ModelName {
                name: link,
                kind: ModelNameKind::ForwardRelation {
                    related: parent.static_class_literal(db),
                    null: false,
                    is_many: false,
                },
            });
        }
    }
    if !has_primary_key {
        names.push(ModelName {
            name: Name::new_static("id"),
            kind: ModelNameKind::Field,
        });
    }

    ModelNames {
        names: names.into_boxed_slice(),
        is_complete,
    }
}

/// One name of a path.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PathStep<'db> {
    name: Name,
    /// The model that has the name and what the name refers to, or `None` for a name that we do
    /// not check: a name after a field that holds a value, after a relation whose related model
    /// we cannot resolve, or of a model whose names we do not all see. It is also `None` for the
    /// name of a [`PathError::UnknownName`].
    resolved: Option<(StaticClassLiteral<'db>, ModelNameKind<'db>)>,
}

/// Why we cannot resolve a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PathError {
    /// A model whose names we all see has no field or relation with a name of the path. The name
    /// can still be a relation from another model, which we do not see.
    UnknownName,
}

/// A path such as `author__name`, resolved name by name, starting from a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResolvedPath<'db> {
    /// The names up to the first name that cannot be resolved, which is the last one.
    steps: Box<[PathStep<'db>]>,
    error: Option<PathError>,
}

impl<'db> ResolvedPath<'db> {
    /// Returns what the last name of the path refers to, or `None` if we do not check it or the
    /// path cannot be resolved.
    pub(super) fn target(&self) -> Option<ModelNameKind<'db>> {
        let (_, kind) = self.steps.last()?.resolved?;
        Some(kind)
    }

    /// Returns the type of the value that the path names in a row of `values_list()`, or `None` if
    /// we do not know it.
    ///
    /// A field that holds a value has the type of its attribute. A relation field names the key
    /// that the row stores: the value of `<field>_id` for a foreign key, and the primary key of
    /// the related model for a many-to-many field. The value can also be `None` if a nullable or
    /// many-to-many relation on the way, or a many-to-many field at the end, can leave a row
    /// without a related object.
    ///
    /// A path with a name that the model does not have (see [`PathError::UnknownName`]) has the
    /// type `Unknown`. Django rejects such a path, unless the name is a relation from another
    /// model, which we do not see.
    pub(super) fn value_type(
        &self,
        db: &'db dyn Db,
        env: &ProgramEnvironment<'db>,
    ) -> Option<Type<'db>> {
        if self.error.is_some() {
            return Some(Type::unknown());
        }
        let (last, relations) = self.steps.split_last()?;
        let (model, kind) = last.resolved?;
        let member = |model: StaticClassLiteral<'db>, name: &str| {
            Type::instance(db, env, model.default_specialization(db))
                .member(db, env, name)
                .place
                .ignore_possibly_undefined()
        };
        let ty = match kind {
            ModelNameKind::Field => member(model, &last.name)?,
            ModelNameKind::ForwardRelation { is_many: false, .. } => {
                member(model, &Name::concat(&[&last.name, "_id"]))?
            }
            // Django reads the key from the column of the many-to-many table through a LEFT OUTER
            // JOIN, which gives `None` for a row without related objects.
            ModelNameKind::ForwardRelation {
                related,
                is_many: true,
                ..
            } => {
                UnionType::from_two_elements(db, env, member(related?, "pk")?, Type::none(db, env))
            }
        };
        // Every name before the last one is a relation, because a name after a field that holds a
        // value is not checked.
        let is_nullable = relations.iter().any(|step| {
            matches!(
                step.resolved,
                Some((_, ModelNameKind::ForwardRelation { null, is_many, .. })) if null || is_many
            )
        });
        Some(if is_nullable {
            UnionType::from_two_elements(db, env, ty, Type::none(db, env))
        } else {
            ty
        })
    }
}

/// Resolve the path `path`, such as `author__name`, on the model `model`, as Django does for the
/// field names of `values_list()` and other `QuerySet` methods.
///
/// Each name is looked up on the model that the previous name leads to. A relation field leads to
/// its related model:
/// ```py
/// class Author(models.Model):
///     name = models.CharField(max_length=100)
///
/// class Book(models.Model):
///     author = models.ForeignKey(Author, on_delete=models.CASCADE)
///
/// Book.objects.values_list("author__name")  # `author` is a relation, `name` a field
/// ```
///
/// The names after a field that holds a value are not checked, because they can be transforms or
/// lookups, such as `length` in `title__length`.
pub(super) fn resolve_path<'db>(
    db: &'db dyn Db,
    model: StaticClassLiteral<'db>,
    path: &str,
) -> ResolvedPath<'db> {
    let mut steps = Vec::new();
    let mut current = Some(model);
    for name in path.split(LOOKUP_SEP) {
        let resolved = match current {
            Some(model) => {
                let names = model_names(db, model);
                match names.get(name) {
                    Some(kind) => Some((model, kind)),
                    None if names.is_complete => {
                        steps.push(PathStep {
                            name: Name::new(name),
                            resolved: None,
                        });
                        return ResolvedPath {
                            steps: steps.into_boxed_slice(),
                            error: Some(PathError::UnknownName),
                        };
                    }
                    None => None,
                }
            }
            None => None,
        };
        current = match resolved {
            Some((_, ModelNameKind::ForwardRelation { related, .. })) => related,
            _ => None,
        };
        steps.push(PathStep {
            name: Name::new(name),
            resolved,
        });
    }
    ResolvedPath {
        steps: steps.into_boxed_slice(),
        error: None,
    }
}
