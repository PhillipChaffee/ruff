# Django integrations

Smaller pieces of Django behavior, and of libraries built on Django.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs==6.1.3",
    "djangorestframework==3.18.3",
    "djangorestframework-stubs==3.18.2",
]
```

## Models looked up by name

`apps.get_model()` returns the model class for an app label and a model name, given separately or as
`"<app label>.<model>"`:

`library/__init__.py`:

```py
# empty
```

`library/models.py`:

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)
```

`report.py`:

```py
from django.apps import apps

reveal_type(apps.get_model("library", "Book"))  # revealed: type[Book]
reveal_type(apps.get_model("library.Book"))  # revealed: type[Book]
reveal_type(apps.get_model("library.Book", None))  # revealed: type[Book]

def _(label: str):
    reveal_type(apps.get_model(label))  # revealed: type[Any]
```

Only `get_model()` is refined. `get_registered_model()` also returns the model class, but keeps its
declared type:

```py
from django.apps import apps

# TODO: Infer `type[Book]` for `get_registered_model()`.
reveal_type(apps.get_registered_model("library", "Book"))  # revealed: type[Model]
```

A migration's `RunPython` function receives a `StateApps` registry, which holds historical models.
They can differ from the models in the source code, so `get_model()` on a `StateApps` keeps the
declared type:

`history.py`:

```py
from django.db.migrations.state import StateApps

def _(state: StateApps):
    reveal_type(state.get_model("library", "Book"))  # revealed: type[Any]
```

The stubs also let such a function declare its registry as `Apps`. Django looks for an app's
migrations in its `migrations` package, so in that package `get_model()` keeps the declared type
whatever the registry's declared class:

`library/migrations/__init__.py`:

```py
# empty
```

`library/migrations/0002_copy_titles.py`:

```py
from django.apps.registry import Apps

def forwards(apps: Apps, schema_editor) -> None:
    Book = apps.get_model("library", "Book")
    reveal_type(Book)  # revealed: type[Any]
    # The historical model can have fields that the current model no longer has.
    Book(old_title="Dune")  # ok
```

We only find the models of the project's apps, so a model of an installed package keeps the declared
type too:

`auth_report.py`:

```py
from django.apps import apps

reveal_type(apps.get_model("auth", "User"))  # revealed: type[Any]
```

When the registry is a union, its `Apps` element is refined, also when another element's
`get_model()` has overloads:

`catalog.py`:

```py
from typing import overload

from django.apps.registry import Apps

class Catalog:
    @overload
    def get_model(self, label: str, name: str) -> type[int]: ...
    @overload
    def get_model(self, label: bytes, name: str) -> type[str]: ...
    def get_model(self, label: str | bytes, name: str) -> type:
        raise NotImplementedError

def _(registry: Apps | Catalog):
    reveal_type(registry.get_model("library", "Book"))  # revealed: type[Book | int]
```

## Choices classes

Django accepts both a choices class and its `choices` attribute as the `choices` argument of a
field, but we reject the class itself (see <https://github.com/astral-sh/ty/issues/4597>):

```py
from django.db import models

class Status(models.TextChoices):
    DRAFT = "D", "Draft"
    PUBLISHED = "P", "Published"

class Article(models.Model):
    # TODO: Accept a choices class for `choices`.
    status = models.CharField(max_length=10, choices=Status)  # error: [invalid-argument-type]

class Review(models.Model):
    status = models.CharField(max_length=10, choices=Status.choices)  # ok
```

## REST framework serializers

Like a model or a model form, a Django REST framework serializer is configured through a nested
`Meta` class, and a subclass can replace it:

```py
from django.db import models
from rest_framework import serializers

class Book(models.Model):
    title = models.CharField(max_length=200)

class BookSerializer(serializers.ModelSerializer[Book]):
    class Meta:  # ok
        model = Book
        fields = ["title"]

class FullBookSerializer(BookSerializer):
    class Meta:  # ok
        model = Book
        fields = "__all__"
```

Django REST framework reads `Meta` on any serializer, not only on a model serializer, so this also
holds for a plain serializer:

```py
from typing import Any

class ReportSerializer(serializers.Serializer[Any]):
    class Meta: ...

class DailyReportSerializer(ReportSerializer):
    class Meta: ...  # ok
```

A class that is not a serializer still may not replace the `Meta` class of its base:

```py
class Settings:
    class Meta: ...

class LocalSettings(Settings):
    class Meta: ...  # error: [incompatible-attribute-override]
```

## Attributes set up by other libraries

When Django creates a model class, it calls `contribute_to_class(cls, name)` on each class attribute
that has that method, and the method decides what the attribute becomes. django-simple-history's
`HistoricalRecords` installs a manager this way. We cannot see what an object from outside Django
installs, so the attribute has the type `Any`:

```py
from typing import Any

from django.db import models

class AuditTrail:
    def contribute_to_class(self, cls: Any, name: str) -> None: ...

class Note:
    pass

class Book(models.Model):
    audit = AuditTrail()
    note = Note()

reveal_type(Book.audit)  # revealed: Any
Book.audit.filter(title="Dune")  # ok

def _(book: Book):
    reveal_type(book.audit)  # revealed: Any
    reveal_type(book.note)  # revealed: Note
```

Django only calls the method on an object that is not a class, so a class with the method, and a
method of the model itself, keep their types:

```py
class Magazine(models.Model):
    trail_class = AuditTrail

    def summary(self) -> str:
        return ""

reveal_type(Magazine.trail_class)  # revealed: <class 'AuditTrail'>

def _(magazine: Magazine):
    reveal_type(magazine.summary())  # revealed: str
```

Django looks the method up with `hasattr()`, which finds any attribute on an object whose class
defines `__getattr__`, so such an attribute has the type `Any` too:

```py
class Proxy:
    def __getattr__(self, name: str) -> Any:
        raise NotImplementedError

class Report(models.Model):
    options = Proxy()

reveal_type(Report.options)  # revealed: Any
```

A subclass of a Django class keeps its type, even when it overrides `contribute_to_class`:

```py
class AuditedCharField(models.CharField):
    def contribute_to_class(self, cls: Any, name: str, private_only: bool = False) -> None:
        super().contribute_to_class(cls, name, private_only)

class Article(models.Model):
    title = AuditedCharField(max_length=200)

def _(article: Article):
    reveal_type(article.title)  # revealed: str
```
