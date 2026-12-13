# Django managers

A manager is the interface through which a model runs its queries.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = ["django-stubs==6.1.3"]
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

# TODO: Infer `Book` for `Book.published.get()`.
reveal_type(Book.published.get())  # revealed: Unknown & Book
```

The model goes to `Manager`, not to a generic base class of the manager that is not a manager:

```py
class Cached[T]:
    pass

class CachedManager(Cached[str], models.Manager):  # error: [missing-type-argument]
    pass

class Novel(models.Model):
    objects = CachedManager()

reveal_type(Novel.objects)  # revealed: CachedManager & Manager[Novel, QuerySet[Novel, Novel]]
```

## Managers inherited from an abstract model

A model inherits the managers of its abstract base classes, bound to itself:

```py
from django.db import models

class Publication(models.Model):
    objects = models.Manager()

    class Meta:
        abstract = True

class Magazine(Publication):
    pass

reveal_type(Magazine.objects.get())  # revealed: Magazine
```

## Managers inherited from a concrete model

A child in multi-table inheritance also inherits the managers of its parent, bound to itself. A
manager class that names the parent keeps its own methods:

```py
from django.db import models

class AuthorManager(models.Manager["Author"]):
    pass

class Author(models.Model):
    objects = AuthorManager()

class Writer(Author):
    pass

reveal_type(Author.objects)  # revealed: AuthorManager
reveal_type(Writer.objects)  # revealed: AuthorManager & Manager[Writer, QuerySet[Writer, Writer]]
reveal_type(Writer.objects.get())  # revealed: Writer
```

## Managers redeclared in a subclass

A model can declare a manager under the name of an inherited one, also as a `ClassVar`. It overrides
the manager that a base class declares, not the copy that Django binds to the models in between:

```py
from typing import ClassVar

from django.db import models

class Publication(models.Model):
    objects = models.Manager()

    class Meta:
        abstract = True

class Periodical(Publication):
    pass

class Magazine(Periodical):
    objects: ClassVar[models.Manager["Magazine"]] = models.Manager()  # ok

class Journal(Periodical):
    objects = models.Manager()

class Review(Journal):
    objects: ClassVar[models.Manager["Review"]] = models.Manager()  # ok
```

A base class can also declare its manager as a `ClassVar`, and a subclass can redeclare it without
an annotation:

```py
class Newsletter(models.Model):
    objects: ClassVar[models.Manager["Newsletter"]] = models.Manager()

    class Meta:
        abstract = True

class Digest(Newsletter):
    objects = models.Manager()  # ok
```

We check such a declaration against the manager that the base class declares:

```py
class Bulletin(Periodical):
    objects: int = 0  # error: [incompatible-attribute-override]
```

## Managers of Django's own models

We use the managers of Django's own models as django-stubs declares them. It declares the manager of
`AbstractUser` as `ClassVar[UserManager[Self]]`, so a subclass already has a manager of its own
model. A custom user model can redeclare it, as Django allows:

```py
from typing import ClassVar

from django.contrib.auth.base_user import AbstractBaseUser, BaseUserManager
from django.contrib.auth.models import AbstractUser, UserManager

class Member(AbstractUser):
    objects = UserManager()  # ok

class Typed(AbstractUser):
    objects: ClassVar[UserManager["Typed"]] = UserManager()  # ok

class StaffManager(UserManager["Staff"]):
    pass

class Staff(AbstractUser):
    objects: ClassVar[StaffManager] = StaffManager()  # ok

class Admin(AbstractUser):
    pass

reveal_type(Admin.objects)  # revealed: UserManager[Admin]
reveal_type(Admin.objects.get())  # revealed: Admin
reveal_type(Member.objects.get())  # revealed: Member
reveal_type(Staff.objects.get())  # revealed: Staff
```

The stubs declare a `UserManager`, so they reject a manager that is only a `BaseUserManager`:

```py
class GuestManager(BaseUserManager["Guest"]):
    pass

class Guest(AbstractUser):
    objects = GuestManager()  # error: [invalid-assignment]
```

`AbstractBaseUser` declares no manager:

```py
class AccountManager(BaseUserManager["Account"]):
    pass

class Account(AbstractBaseUser):
    objects = AccountManager()  # ok

reveal_type(Account.objects.get())  # revealed: Account
```

The manager of `AbstractUser` comes first in the MRO, so it is the one that a subclass inherits, as
in Django:

```py
from django.db import models

class Tracked(models.Model):
    objects = models.Manager()

    class Meta:
        abstract = True

class Editor(AbstractUser, Tracked):
    pass

reveal_type(Editor.objects)  # revealed: UserManager[Editor]
```

A manager class that names one of Django's models keeps that model, as the stubs declare it:

```py
from django.contrib.contenttypes.models import ContentType

class ContentKind(ContentType):
    class Meta:
        proxy = True

reveal_type(ContentKind.objects)  # revealed: ContentTypeManager
```

## Manager class that names another model

Django binds a manager to the model that declares it, even when the manager class names another
model. The model that the class names remains in the type, so `get()` gives an `Author & Book`,
which code can use as the `Book` that Django returns:

```py
from django.db import models

class AuthorManager(models.Manager["Author"]):
    pass

class Author(models.Model):
    pass

class Book(models.Model):
    title = models.CharField(max_length=200)

    objects = AuthorManager()

reveal_type(Book.objects.get())  # revealed: Author & Book
Book.objects.create(title="Dune")  # ok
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

Such a class can also override a method that it copies:

```py
class FeaturedManager(models.Manager.from_queryset(ArticleQuerySet)):
    def published(self) -> ArticleQuerySet:  # ok
        return self.get_queryset().published()
```

## Custom `QuerySet` that does not name its model

A manager created from a custom `QuerySet` class that does not name its model has an unknown model.
Django binds the manager to the model that declares it, and the manager keeps the methods of the
`QuerySet` class:

```py
from django.db import models

class BookQuerySet(models.QuerySet):  # error: [missing-type-argument]
    def published(self) -> "BookQuerySet":
        return self

class Book(models.Model):
    objects = BookQuerySet.as_manager()
    reviewed = models.Manager.from_queryset(BookQuerySet)()

reveal_type(Book.objects)  # revealed: Manager[Book, BookQuerySet]
reveal_type(Book.objects.get())  # revealed: Book
reveal_type(Book.objects.published())  # revealed: BookQuerySet
reveal_type(Book.reviewed)  # revealed: Manager[Book, BookQuerySet]
```

## `from_queryset()` of other classes

`from_queryset()` only specializes a manager class whose type parameters are those of `Manager`, the
model and the `QuerySet` class. Another generic manager class keeps the declared return type:

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)

class BookQuerySet(models.QuerySet[Book]):
    pass

class SoftDeleteManager[T: models.Model](models.Manager[T]):
    pass

reveal_type(SoftDeleteManager.from_queryset(BookQuerySet))  # revealed: type[SoftDeleteManager[Unknown]]
```

So does a class that is not a manager, even with two type parameters:

```py
class Registry[K, V]:
    @classmethod
    def from_queryset(cls, queryset_class: type) -> str:
        return queryset_class.__name__

reveal_type(Registry.from_queryset(BookQuerySet))  # revealed: str
```

A manager class without type parameters also keeps the declared return type, `type[Self]`, so the
manager that it creates does not have the methods of the `QuerySet` class:

```py
class CustomManager(models.Manager):  # error: [missing-type-argument]
    def manager_only_method(self) -> None:
        pass

class CustomQuerySet(models.QuerySet):  # error: [missing-type-argument]
    def manager_and_queryset_method(self) -> None:
        pass

class Shelf(models.Model):
    objects = CustomManager.from_queryset(CustomQuerySet)()

Shelf.objects.manager_only_method()  # ok
# TODO: Copy the methods of `CustomQuerySet` to the manager class that `from_queryset()` creates.
Shelf.objects.manager_and_queryset_method()  # error: [missing-attribute]
```

## Methods that the manager does not copy

The manager only has the public methods that the custom `QuerySet` class adds. Django does not copy
private methods, other attributes, or the methods of `QuerySet` that only make sense on a
`QuerySet`, such as `delete()`:

```py
from django.db import models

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

## `create()` of a custom `QuerySet`

A `create()` method that the custom `QuerySet` class defines replaces Django's, and keeps its own
parameters, also on the manager:

```py
from typing import Any

from django.db import models

class ImportQuerySet(models.QuerySet["Import"]):
    def create(self, **kwargs: Any) -> "Import":
        return super().create(**{name.removeprefix("raw_"): value for name, value in kwargs.items()})

class Import(models.Model):
    title = models.CharField(max_length=200)

    objects = ImportQuerySet.as_manager()

def _():
    reveal_type(Import.objects.create(raw_title="Dune"))  # revealed: Import
```
