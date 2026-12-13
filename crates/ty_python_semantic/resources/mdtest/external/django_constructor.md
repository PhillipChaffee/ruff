# Django model constructors and exceptions

Django generates a constructor and exception classes for each model.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = ["django-stubs==6.1.3"]
```

## Constructor arguments

Besides its fields, a model accepts keywords for the primary key, for the ID attribute of a foreign
key, and for its properties:

```py
from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    title = models.CharField(max_length=200)
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

    @property
    def label(self) -> str:
        return self.title

    @label.setter
    def label(self, value: str) -> None:
        self.title = value

def _(author: Author):
    Book(id=1, title="Dune", author=author)  # ok
    Book(pk=1, author_id=author.pk, label="Dune")  # ok

    Book(author="Frank Herbert")  # error: [invalid-argument-type]
    Book(describe="Dune")  # error: [unknown-argument]
```

The model's properties are keywords, but not the attributes that every object has:

```py
Book(__class__=Book)  # error: [unknown-argument]
```

## Reverse one-to-one relation

Django also accepts the name of a one-to-one relation that another model has to it as a keyword, and
assigns the related instance. ty does not know the reverse side of a relation yet, so it rejects the
name:

```py
from django.db import models

class Venue(models.Model):
    name = models.CharField(max_length=100)

class Kitchen(models.Model):
    venue = models.OneToOneField(Venue, related_name="kitchen", on_delete=models.CASCADE)

def _(kitchen: Kitchen):
    # TODO: Django accepts a reverse one-to-one name here.
    Venue(name="Hall", kitchen=kitchen)  # error: [unknown-argument]
    # TODO: Django accepts a reverse one-to-one name here.
    Venue(name="Hall", kitchen=None)  # error: [unknown-argument]
```

## Positional arguments

Django assigns positional arguments to the model's fields in order. We do not check them:

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)

Book("Dune")  # ok
```

## Fields of an abstract base

A model also accepts the fields that it inherits from an abstract model:

```py
from django.db import models

class Timestamped(models.Model):
    created = models.DateTimeField()

    class Meta:
        abstract = True

class Ebook(Timestamped):
    size = models.IntegerField()

Ebook(created="2024-01-01", size=1)  # ok
Ebook(size=None)  # error: [invalid-argument-type]
Ebook(pages=1)  # error: [unknown-argument]
```

## Field removed from an abstract base

A model removes a field that it would inherit from an abstract model by assigning `None` to the
field's name, so the name is not a keyword:

```py
from django.db import models

class Named(models.Model):
    name = models.CharField(max_length=100)

    class Meta:
        abstract = True

class Anonymous(Named):
    name = None

Anonymous(name="Dune")  # error: [unknown-argument]
```

## Fields of a base class that is not a model

Django ignores a field in a base class that is not a model, so its name is not a keyword:

```py
from django.db import models

class Extra:
    extra = models.CharField(max_length=10)

class Book(Extra, models.Model):
    title = models.CharField(max_length=200)

Book(title="Dune")  # ok
Book(extra="x")  # error: [unknown-argument]
```

## Name defined in more than one class

A property that a model overrides, or that a field of the model replaces, is one keyword. The
field's keyword keeps the field's type:

```py
from django.db import models

class Labeled:
    @property
    def label(self) -> str:
        return ""

    @property
    def title(self) -> str:
        return ""

class Book(Labeled, models.Model):
    title = models.CharField(max_length=200)

    @property
    def label(self) -> str:
        return self.title

# revealed: (self: Book, /, *args: Any, title: str | int | Combinable = ..., id: int | str | None | Combinable = ..., pk: int | str | None | Combinable = ..., label: Any = ...) -> None
reveal_type(Book.__init__)
```

## Writes through `id`, `pk` and `_id`

The `id`, `pk` and `<field>_id` keywords accept the same values as an assignment to the attribute.
The automatic primary key accepts `None` and a string, and the ID of a foreign key accepts what the
primary key of the related model accepts:

```py
from django.db import models

class Author(models.Model):
    pass

class Book(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

Book(author_id="1")  # ok
Book(id="1", pk=None)  # ok

Book(author_id=object())  # error: [invalid-argument-type]
Book(id=b"invalid")  # error: [invalid-argument-type]
Book(pk=b"invalid")  # error: [invalid-argument-type]
```

## Custom primary key

A model whose primary key is another field has no `id`:

```py
from django.db import models

class Book(models.Model):
    isbn = models.CharField(max_length=13, primary_key=True)

Book(isbn="9780441013593", pk="9780441013593")  # ok
Book(id=1)  # error: [unknown-argument]
```

## Query expressions

The constructor stores a value on the instance as an assignment does, so a keyword accepts a query
expression, which Django resolves when it inserts the row, and rejects what an assignment rejects:

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)
    pages = models.IntegerField()

Book(title=models.Value("Dune"), pages=models.Value(412))  # ok
Book(pages=None)  # error: [invalid-argument-type]
```

## Foreign key values

The constructor assigns a foreign key through Django's relation descriptor, which raises a
`ValueError` for a value that is neither a model instance nor `None`. A foreign key keyword does not
accept a query expression:

```py
from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Novel(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

def _(author: Author):
    Novel(author=author)  # ok
    Novel(author=models.F("author"))  # error: [invalid-argument-type]
```

## Annotated field

An annotation that the field matches, but that narrows its types, decides the types of the keyword.
Here the field comes from a function whose return type leaves the types open:

```py
from typing import Any

from django.db import models

def char_field() -> models.CharField[Any, Any]:
    return models.CharField(max_length=5)

class Leaflet(models.Model):
    title: "models.CharField[str, str]" = char_field()

Leaflet(title="Dune")  # ok
Leaflet(title=1)  # error: [invalid-argument-type]
```

## Unpacked dictionary

As for any call with typed keyword parameters, such as a dataclass constructor, ty checks the value
type of a dictionary unpacked with `**` against each keyword, so a `dict[str, str]` is rejected for
a model with a foreign key, even though Django accepts a dictionary without that key:

```py
from dataclasses import dataclass
from typing import Any

from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    title = models.CharField(max_length=200)
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

@dataclass
class BookData:
    title: str
    author: Author

def _(row: dict[str, str], data: dict[str, Any]):
    Book(**row)  # error: [invalid-argument-type]
    BookData(**row)  # error: [invalid-argument-type]

    Book(**data)  # ok
```

A model whose keywords all accept a string takes a `dict[str, str]`. So do a row that
`csv.DictReader` reads, a `TypedDict` whose keys are the model's fields, and the keyword arguments
that a function forwards:

```py
import csv
from typing import TypedDict

class Note(models.Model):
    text = models.CharField(max_length=200)

class NoteData(TypedDict):
    text: str

def _(row: dict[str, str], data: NoteData, path: str):
    Note(**row)  # ok
    Note(**data)  # ok

    with open(path) as file:
        for line in csv.DictReader(file):
            Note(**line)  # ok

def make_note(**fields: str) -> Note:
    return Note(**fields)  # ok
```

## Model that defines `__init__`

A model that defines `__init__`, or inherits it from a base class other than `Model`, is checked
against that method instead:

```py
from typing import Any

from django.db import models

class Custom(models.Model):
    title = models.CharField(max_length=200)

    def __init__(self, *args: Any, source: str = "", **kwargs: Any) -> None:
        super().__init__(*args, **kwargs)

class CustomBase(models.Model):
    def __init__(self, *args: Any, source: str = "", **kwargs: Any) -> None:
        super().__init__(*args, **kwargs)

    class Meta:
        abstract = True

class CustomChild(CustomBase):
    title = models.CharField(max_length=200)

Custom(source="import", anything=1)  # ok
CustomChild(source="import", anything=1)  # ok
```

## Keywords of `create()`

`create()` and `acreate()` pass their keywords to the constructor, so they are checked in the same
way:

```py
from typing import Any

from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    title = models.CharField(max_length=200)
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

def _(author: Author):
    reveal_type(Book.objects.create(title="Dune", author=author))  # revealed: Book
    Book.objects.create(titel="Dune")  # error: [unknown-argument]
    Book.objects.create(author="Frank Herbert")  # error: [invalid-argument-type]

async def _():
    await Book.objects.acreate(titel="Dune")  # error: [unknown-argument]
```

As in the constructor, the name of the reverse side of a one-to-one relation is rejected, although
Django accepts it:

```py
class Venue(models.Model):
    pass

class Kitchen(models.Model):
    venue = models.OneToOneField(Venue, on_delete=models.CASCADE, related_name="kitchen")

def _(kitchen: Kitchen):
    # TODO: Django accepts a reverse one-to-one name here.
    Venue.objects.create(kitchen=kitchen)  # error: [unknown-argument]
```

So does `create()` on a `QuerySet`:

```py
def _():
    Book.objects.filter(title="Dune").create(titel="Dune")  # error: [unknown-argument]
```

`create()` takes the same unpacked dictionaries as the constructor (see "Unpacked dictionary"):

```py
import csv
from typing import TypedDict

class Note(models.Model):
    text = models.CharField(max_length=200)

class NoteData(TypedDict):
    text: str

def _(data: NoteData, path: str):
    Note.objects.create(**data)  # ok

    with open(path) as file:
        for row in csv.DictReader(file):
            Note.objects.create(**row)  # ok

def create_note(**fields: str) -> Note:
    return Note.objects.create(**fields)  # ok
```

A model that defines `__init__` takes the keywords of that method:

```py
class Custom(models.Model):
    title = models.CharField(max_length=200)

    def __init__(self, *args: Any, source: str = "", **kwargs: Any) -> None:
        super().__init__(*args, **kwargs)

Custom.objects.create(source="import", anything=1)  # ok
```

`create()` passes no positional arguments, so a parameter of `__init__` that takes a positional
argument is a keyword of `create()`, and `*args` is left out:

```py
class Imported(models.Model):
    def __init__(self, source: str = "", *args: Any, **kwargs: Any) -> None:
        super().__init__(*args, **kwargs)

Imported.objects.create(source="import")  # ok
Imported.objects.create("import")  # error: [too-many-positional-arguments]
Book.objects.create("Dune")  # error: [too-many-positional-arguments]
```

A keyword that the declared method already takes keeps its declared type, as it does in Django, even
if the model has a field of that name. For example, `create()` of the manager of a many-to-many
relation takes `through_defaults`:

```py
from django.db.models.fields.related_descriptors import ManyRelatedManager

class Tag(models.Model):
    through_defaults = models.CharField(max_length=50)

def _(tags: ManyRelatedManager[Tag, Any]):
    tags.create(through_defaults={"weight": 1})  # ok
    tags.create(through_defaults="featured")  # error: [invalid-argument-type]
    # revealed: (*, through_defaults: Mapping[str, Any] | None = ..., id: int | str | None | Combinable = ..., pk: int | str | None | Combinable = ...) -> Tag
    reveal_type(tags.create)
```

## Keywords of `update()`

`update()` and `aupdate()` do not call the constructor. They take the fields of a model that defines
`__init__`, not the parameters of that method:

```py
from typing import Any

from django.db import models

class Custom(models.Model):
    title = models.CharField(max_length=200)

    def __init__(self, *args: Any, source: str = "", **kwargs: Any) -> None:
        super().__init__(*args, **kwargs)

Custom.objects.update(title="Dune")  # ok
Custom.objects.update(source="import")  # error: [unknown-argument]

async def _():
    await Custom.objects.aupdate(source="import")  # error: [unknown-argument]
```

The same holds for a model that inherits `__init__` from a concrete model:

```py
class CustomChild(Custom):
    pass

CustomChild.objects.update(title="Dune")  # ok
CustomChild.objects.update(source="import")  # error: [unknown-argument]
```

## Keywords of a `QuerySet` of any model

A manager or a `QuerySet` whose type does not name a concrete model, such as `QuerySet[Model]` in a
function that takes a queryset of any model, keeps the declared keywords, which accept anything:

```py
from django.db import models

def _(queryset: models.QuerySet[models.Model], manager: models.Manager[models.Model]):
    queryset.create(title="Dune")  # ok
    queryset.update(title="Dune")  # ok
    manager.create(title="Dune")  # ok
    manager.update(title="Dune")  # ok
```

## Base class of unknown type

A base class whose type we do not know can add fields and properties, so a model with such a base
keeps the declared constructor, which accepts any keyword:

```py
from typing import Any

from django.db import models

def mixin() -> Any: ...

class Tracked(mixin(), models.Model):
    title = models.CharField(max_length=200)

Tracked(tracked_at="2024-01-01")  # ok
```

So do `create()` and `update()` of a manager that such a model declares:

```py
class Logged(mixin(), models.Model):
    title = models.CharField(max_length=200)

    objects = models.Manager()

Logged.objects.create(logged_at="2024-01-01")  # ok
Logged.objects.update(logged_at="2024-01-01")  # ok
```

## Field added by a library

A field class outside Django can add more fields to the model in `contribute_to_class()`, as
django-money's `MoneyField` adds a currency field. A model with such a field keeps the declared
constructor:

```py
from django.db import models

class PriceField(models.DecimalField):
    def contribute_to_class(self, cls: type[models.Model], name: str, private_only: bool = False) -> None:
        super().contribute_to_class(cls, name, private_only)
        cls.add_to_class(f"{name}_currency", models.CharField(max_length=3))

class Item(models.Model):
    price = PriceField(max_digits=10, decimal_places=2)

Item(price=1, price_currency="EUR")  # ok
```

A child in multi-table inheritance with such a field keeps the declared constructor too, and not the
constructor of its parent:

```py
class Shop(models.Model):
    name = models.CharField(max_length=50)

class Store(Shop):
    rent = PriceField(max_digits=10, decimal_places=2)

Store(name="x", rent=1, rent_currency="EUR")  # ok
```

## Custom metaclass

A metaclass that extends Django's `ModelBase`, as django-mptt's does, can add fields to the model. A
model with such a metaclass keeps the declared constructor:

```py
from typing import Any

from django.db import models
from django.db.models.base import ModelBase

class TreeModelBase(ModelBase):
    def __new__(cls, name: str, bases: tuple[type, ...], attrs: dict[str, Any], **kwargs: Any) -> ModelBase:
        attrs["level"] = models.PositiveIntegerField(default=0)
        return super().__new__(cls, name, bases, attrs, **kwargs)

class Node(models.Model, metaclass=TreeModelBase):
    title = models.CharField(max_length=200)

Node(title="Root", level=0)  # ok
```

## Multi-table inheritance

A child in multi-table inheritance also accepts the fields of its parent, and a `<parent>_ptr`
keyword for the parent's row:

```py
from django.db import models

class Place(models.Model):
    name = models.CharField(max_length=50)

class Restaurant(Place):
    serves_pizza = models.BooleanField(default=False)

def _(place: Place):
    Restaurant(place_ptr=place, name="x")  # ok
    Restaurant(nme="x")  # error: [unknown-argument]
```

## Parent links

A model has a `<parent>_ptr` keyword and a `<parent>_ptr_id` keyword for each concrete parent, and
none for an abstract one. Both accept `None`, the value of a child that has not been saved:

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)

class Timestamped(models.Model):
    created = models.DateTimeField()

    class Meta:
        abstract = True

class Ebook(Book, Timestamped):
    size = models.IntegerField()

def _(book: Book):
    Ebook(title="Dune", created="2024-01-01", size=1, book_ptr=book)  # ok
    Ebook(book_ptr_id=book.pk)  # ok
    Ebook(book_ptr=None, book_ptr_id=None)  # ok

    Ebook(book_ptr="Dune")  # error: [invalid-argument-type]
    Ebook(timestamped_ptr=book)  # error: [unknown-argument]
```

## Explicit parent link

A `OneToOneField` declared with `parent_link=True` is the keyword for the parent's row, instead of
`<parent>_ptr`:

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)

class Ebook(Book):
    book = models.OneToOneField(Book, on_delete=models.CASCADE, parent_link=True, primary_key=True)

def _(book: Book):
    Ebook(book=book, title="Dune")  # ok
    Ebook(book_ptr=book)  # error: [unknown-argument]
```

The child still has the parent's automatic primary key, `id`, as a keyword:

```py
Ebook(id=1, title="Dune")  # ok
```

A relation to the parent that is not a parent link leaves the `<parent>_ptr` keyword in place:

```py
class Sequel(Book):
    prequel = models.OneToOneField(Book, on_delete=models.CASCADE, related_name="next_book")

def _(book: Book):
    Sequel(book_ptr=book, prequel=book)  # ok
```

## Proxy model

A proxy model accepts the keywords of its concrete model, including the concrete model's parent
links, and has no parent link of its own:

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)

class Ebook(Book):
    size = models.IntegerField()

class EbookProxy(Ebook):
    class Meta:
        proxy = True

def _(book: Book):
    EbookProxy(title="Dune", size=1, book_ptr=book)  # ok
    EbookProxy(ebook_ptr=None)  # error: [unknown-argument]
```

## Models of Django's own apps

django-stubs declares the fields of Django's own models, such as `Group`, with annotations, and
these fields are keywords:

```py
from django.contrib.auth.models import AbstractUser, Group, User
from django.db import models

Group(name="editors")  # ok
Group(nme="editors")  # error: [unknown-argument]
```

Django's abstract models, such as `AbstractUser`, are abstract, although django-stubs declares their
`Meta.abstract` option without a value. `User` and a model that inherits from `AbstractUser` accept
the fields of `AbstractUser`. `AbstractUser` has no database table, so there is no
`abstractuser_ptr` keyword:

```py
class Member(AbstractUser):
    nickname = models.CharField(max_length=50)

User(username="alice", email="alice@example.com")  # ok
Member(username="alice", nickname="Al")  # ok

User(usrname="alice")  # error: [unknown-argument]
Member(nicname="Al")  # error: [unknown-argument]
Member(abstractuser_ptr=None)  # error: [unknown-argument]
```

A user model that declares its own primary key has no `id`, because `AbstractUser` adds none:

```py
class Account(AbstractUser):
    uuid = models.UUIDField(primary_key=True)

Account(id=1)  # error: [unknown-argument]
```

django-stubs uses Django's abstract models in place of a project's model, such as `AbstractBaseUser`
for the user model. So a call to the class that `get_user_model()` returns keeps the declared
constructor, and an instance has the automatic primary key of a concrete model:

```py
from django.contrib.auth import get_user_model
from django.contrib.auth.base_user import AbstractBaseUser

def _(user: AbstractBaseUser):
    get_user_model()(username="alice", nickname="Al")  # ok
    reveal_type(user.id)  # revealed: int
```

A call to a `type[AbstractUser]` creates an instance of a concrete subclass, such as a project's
user model, which can have more fields, so it keeps the declared constructor too:

```py
def _(user_model: type[AbstractUser]):
    user_model(username="alice", nickname="Al")  # ok
```

## Abstract model

Django cannot create an instance of an abstract model. A call to the type of `self` in a method of
an abstract model creates an instance of a concrete subclass, which can have more fields, so an
abstract model keeps the declared constructor:

```py
from typing import Self

from django.db import models

class Publication(models.Model):
    title = models.CharField(max_length=200)

    class Meta:
        abstract = True

    def copy(self) -> Self:
        return type(self)(id=None, title=self.title)  # ok
```

## Model exceptions

Every model has its own `DoesNotExist`, `MultipleObjectsReturned` and `NotUpdated` exceptions,
subclasses of `ObjectDoesNotExist`, `MultipleObjectsReturned` and `ObjectNotUpdated`:

```py
from django.core.exceptions import MultipleObjectsReturned, ObjectDoesNotExist, ObjectNotUpdated
from django.db import models

class Book(models.Model):
    pass

class Author(models.Model):
    pass

reveal_type(Book.DoesNotExist)  # revealed: <class 'DoesNotExist'>
reveal_type(Book.MultipleObjectsReturned)  # revealed: <class 'MultipleObjectsReturned'>
reveal_type(Book.NotUpdated)  # revealed: <class 'NotUpdated'>

def _(book: Book):
    reveal_type(book.DoesNotExist)  # revealed: <class 'DoesNotExist'>

try:
    Book.objects.get(pk=1)
except Book.DoesNotExist as error:
    reveal_type(error)  # revealed: DoesNotExist
```

The exceptions of different models are different classes:

```py
def _(not_found: Book.DoesNotExist, duplicate: Book.MultipleObjectsReturned, stale: Book.NotUpdated):
    error: ObjectDoesNotExist = not_found  # ok
    other: Author.DoesNotExist = not_found  # error: [invalid-assignment]
    base: MultipleObjectsReturned = duplicate  # ok
    not_updated: ObjectNotUpdated = stale  # ok
```

A model that inherits from a concrete model has exceptions that inherit from the parent's:

```py
class Ebook(Book):
    pass

def _(not_found: Ebook.DoesNotExist):
    error: Book.DoesNotExist = not_found  # ok
```

Django creates no exceptions for an abstract model, so it keeps the declarations on `Model`. A model
that inherits from an abstract model has exceptions that inherit from those that `Model` declares:

```py
class Publication(models.Model):
    class Meta:
        abstract = True

class Article(Publication):
    pass

reveal_type(Publication.DoesNotExist)  # revealed: type[ObjectDoesNotExist]
reveal_type(Article.DoesNotExist)  # revealed: <class 'DoesNotExist'>

def _(not_found: Article.DoesNotExist):
    error: ObjectDoesNotExist = not_found  # ok
```

This includes Django's abstract models, such as `AbstractUser`:

```py
from django.contrib.auth.models import AbstractUser

reveal_type(AbstractUser.DoesNotExist)  # revealed: type[ObjectDoesNotExist]
```
