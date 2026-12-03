# Django managers

A manager is the interface through which a model runs its queries.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
]
```

## Managers

The default manager is only available on the model class. Its methods return a `QuerySet`:

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)

reveal_type(Book.objects)  # revealed: Manager[Book, QuerySet[Book, Book]]
reveal_type(Book.objects.all())  # revealed: QuerySet[Book, Book]
reveal_type(Book.objects.first())  # revealed: Book | None

def _(book: Book):
    book.objects  # error: [missing-attribute]
```

A model has no other implicit class attributes. django-stubs declares `objects` through a
`__getattr__` method on the metaclass that only accepts the name `objects`, so we report any other
name as an invalid call to that method:

```py
Book.nonexistent  # error: [invalid-attribute-access]
```

## Managers declared on the model

A manager declared in the class body belongs to the model, like the default manager. Django binds it
to the model when it creates the class, even when the manager class does not name the model:

```py
from django.db import models

class BookManager(models.Manager):  # error: [missing-type-argument]
    pass

class Book(models.Model):
    title = models.CharField(max_length=200)

    objects = models.Manager()
    published = BookManager()

reveal_type(Book.objects)  # revealed: Manager[Book, QuerySet[Book, Book]]
reveal_type(Book.objects.get())  # revealed: Book
reveal_type(Book.objects.filter(title="Dune").first())  # revealed: Book | None
```

A subclass of `Manager` that does not name the model keeps its own class and methods. Its base class
leaves the model unknown, so the methods it inherits from `Manager` still return `Unknown`:

```py
reveal_type(Book.published)  # revealed: BookManager & Manager[Book, QuerySet[Book, Book]]

# TODO: Should be `Book`.
reveal_type(Book.published.get())  # revealed: Unknown & Book
```

A model also inherits the managers of its base classes, bound to itself:

```py
class Publication(models.Model):
    objects = models.Manager()

    class Meta:
        abstract = True

class Magazine(Publication):
    pass

reveal_type(Magazine.objects.get())  # revealed: Magazine
```

## Custom `QuerySet` methods on managers

`QuerySet.as_manager()` and `Manager.from_queryset()` create a manager that has a copy of the custom
`QuerySet`'s methods:

```py
from django.db import models

class ArticleQuerySet(models.QuerySet["Article"]):
    def published(self) -> "ArticleQuerySet":
        return self.filter(published=True)

class Article(models.Model):
    published = models.BooleanField(default=False)

    objects = ArticleQuerySet.as_manager()
    reviewed = models.Manager.from_queryset(ArticleQuerySet)()

reveal_type(Article.objects)  # revealed: Manager[Article, ArticleQuerySet]
reveal_type(Article.objects.all().published())  # revealed: ArticleQuerySet
reveal_type(Article.objects.published())  # revealed: ArticleQuerySet
reveal_type(Article.objects.published().published())  # revealed: ArticleQuerySet

reveal_type(Article.reviewed)  # revealed: Manager[Article, ArticleQuerySet]
reveal_type(Article.reviewed.published())  # revealed: ArticleQuerySet
```

The class that `from_queryset()` returns can also be used as a base class:

```py
class ArticleManager(models.Manager.from_queryset(ArticleQuerySet)):
    def drafts(self) -> ArticleQuerySet:
        return self.filter(published=False)

class Draft(models.Model):
    published = models.BooleanField(default=False)

    objects = ArticleManager()

reveal_type(Draft.objects.drafts())  # revealed: ArticleQuerySet
reveal_type(Draft.objects.published())  # revealed: ArticleQuerySet
```

The manager only has the public methods that the custom `QuerySet` class adds. Django does not copy
private methods, other attributes, or the methods of `QuerySet` that only make sense on a
`QuerySet`, such as `delete()`:

```py
class BookQuerySet(models.QuerySet["Book"]):
    default_ordering = "title"

    def by_title(self, title: str) -> "BookQuerySet":
        return self.filter(title=title)

    def _recent(self) -> "BookQuerySet":
        return self

class Book(models.Model):
    title = models.CharField(max_length=200)

    objects = BookQuerySet.as_manager()

reveal_type(Book.objects.by_title("Example"))  # revealed: BookQuerySet
Book.objects.by_title(1)  # error: [invalid-argument-type]

Book.objects._recent()  # error: [missing-attribute]
Book.objects.default_ordering  # error: [missing-attribute]
Book.objects.delete()  # error: [missing-attribute]
```

A `create()` method that the custom `QuerySet` class defines replaces Django's, and keeps its own
parameters:

```py
from typing import Any

class ImportQuerySet(models.QuerySet["Import"]):
    def create(self, **kwargs: Any) -> "Import":
        return super().create(**{name.removeprefix("raw_"): value for name, value in kwargs.items()})

class Import(models.Model):
    title = models.CharField(max_length=200)

    objects = ImportQuerySet.as_manager()

def _():
    reveal_type(Import.objects.create(raw_title="Dune"))  # revealed: Import
```
