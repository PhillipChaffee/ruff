# Django forms, serializers and other integrations

Smaller pieces of Django behavior, and of libraries built on Django.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
    "djangorestframework==3.18.3",
    "djangorestframework-stubs==3.18.2",
]
```

## Models looked up by name

`apps.get_model()` returns the model class for an app label and a model name, given separately or as
`"<app label>.<model>"`:

`library/__init__.py`:

```py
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

def _(label: str):
    reveal_type(apps.get_model(label))  # revealed: type[Any]
```

The registry that a migration receives holds historical models, which can differ from the models in
the source code, so its models keep the declared type:

```py
from django.db.migrations.state import StateApps

def _(state: StateApps):
    reveal_type(state.get_model("library", "Book"))  # revealed: type[Any]
```

We only find the models of the project's apps, so a model of an installed package keeps the declared
type too:

`auth_report.py`:

```py
from django.apps import apps

reveal_type(apps.get_model("auth", "User"))  # revealed: type[Any]
```

## Choices classes

The `choices` parameter accepts a subclass of Django's `Choices`, such as `TextChoices`:

```py
from django.db import models

class Status(models.TextChoices):
    DRAFT = "D", "Draft"
    PUBLISHED = "P", "Published"

class Priority(models.IntegerChoices):
    LOW = 1, "Low"
    HIGH = 2, "High"

class Article(models.Model):
    status = models.CharField(max_length=1, choices=Status, default=Status.DRAFT)  # ok
    priority = models.IntegerField(choices=Priority, default=Priority.LOW)  # ok

def _(article: Article):
    reveal_type(article.status)  # revealed: str
    reveal_type(article.get_status_display())  # revealed: str
    reveal_type(article.get_priority_display())  # revealed: str
```

Other classes are still rejected:

```py
class Comment(models.Model):
    status = models.CharField(max_length=1, choices=int)  # error: [invalid-argument-type]
```

## Choices attributes

A `Choices` class has `choices`, `values` and `labels` attributes, and each member has a `label`:

```py
from django.db import models

class Status(models.TextChoices):
    DRAFT = "D", "Draft"
    PUBLISHED = "P", "Published"

reveal_type(Status.choices)  # revealed: list[tuple[str, str | _StrPromise]]
reveal_type(Status.values)  # revealed: list[str]
reveal_type(Status.DRAFT.label)  # revealed: str | _StrPromise
```

## Model forms

The nested `Meta` class of a form configures it, and a subclass can replace it:

```py
from django import forms
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)

class BookForm(forms.ModelForm[Book]):
    class Meta:
        model = Book
        fields = ["title"]

class FullBookForm(BookForm):
    class Meta:  # ok
        model = Book
        fields = "__all__"
```

The nested `Meta` class of other classes is still checked:

```py
class Base:
    class Meta:
        pass

class Derived(Base):
    class Meta:  # error: [incompatible-attribute-override]
        pass
```

## REST framework serializers

Django REST framework configures serializers with a nested `Meta` class too, and a subclass can
replace it:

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
class AuditedManager(models.Manager["Article"]):
    def contribute_to_class(self, cls: Any, name: str) -> None:
        super().contribute_to_class(cls, name)

class Article(models.Model):
    objects = AuditedManager()

reveal_type(Article.objects.get())  # revealed: Article
```
