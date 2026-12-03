# Django field names in queries

Queryset methods take field names as strings. We check them against the model's fields.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
]
```

## Lookups

The keyword arguments of `filter()` name fields of the model. Django raises `FieldError` for an
unknown name:

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)

# TODO: Should be an error.
Book.objects.filter(titel="Example")
```

## Field names in queryset methods

`order_by()`, `only()`, `defer()` and `select_related()` take field names as strings, and a name can
follow relations with `__`. Django raises an error for a name that it cannot resolve:

```py
from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    title = models.CharField(max_length=200)
    author = models.ForeignKey(Author, on_delete=models.CASCADE, related_name="books")

Book.objects.order_by("-title", "?", "pk", "author_id", "author__name")  # ok
Author.objects.order_by("books__title")  # ok

Book.objects.order_by("titel")  # error: [invalid-argument-type] "Cannot resolve keyword 'titel' into field"
Book.objects.order_by("-titel")  # error: [invalid-argument-type]
Book.objects.order_by("author__nme")  # error: [invalid-argument-type] "Cannot resolve keyword 'nme' into field"
```

Django no longer accepts a column name qualified with its table:

```py
Book.objects.order_by(
    "library_book.title"  # error: [invalid-argument-type] "Cannot resolve keyword 'library_book.title' into field"
)
```

`only()` and `defer()` take the names of fields:

```py
Book.objects.only("title", "author__name")  # ok
Book.objects.only("titel")  # error: [invalid-argument-type] "Book has no field named 'titel'"
Book.objects.defer("titel")  # error: [invalid-argument-type] "Book has no field named 'titel'"
```

`select_related()` only takes relations:

```py
Book.objects.select_related("author")  # ok
Book.objects.select_related("titel")  # error: [invalid-argument-type]
Book.objects.select_related("title")  # error: [invalid-argument-type] "Non-relational field given in select_related: 'title'"
```

A name that is the ID attribute of a foreign key is not a relation:

```py
Book.objects.select_related(
    "author_id"  # error: [invalid-argument-type] "Invalid field name(s) given in select_related: 'author_id'"
)
```

`values()` and `values_list()` take field names too. They also accept the names that `annotate()`
adds, and anything after a field, which can be a transform:

```py
from django.db.models import Count

Book.objects.values("title", "author__name")  # ok
Book.objects.values_list("title__length", flat=True)  # ok
Book.objects.annotate(n=Count("author")).values("n")  # ok
Book.objects.values("titel")  # error: [invalid-argument-type] "Cannot resolve keyword 'titel' into field"
Book.objects.values_list("author__nme")  # error: [invalid-argument-type] "Cannot resolve keyword 'nme' into field"
```

`values()` adds its keyword arguments to the query before it resolves the field names, so a field
name can also name one of them. We do not see the names that `**` unpacks, so we do not check the
field names of such a call:

```py
from typing import Any

from django.db.models.functions import Length

Book.objects.values("title_length", title_length=Length("title"))  # ok

def _(expressions: dict[str, Any]):
    Book.objects.values("titel", **expressions)  # ok
```

The keyword arguments of `values_list()` are options, not expressions, so they add no names:

```py
Book.objects.values_list("flat", flat=True)  # error: [invalid-argument-type] "Cannot resolve keyword 'flat' into field"
Book.objects.values_list("named", named=True)  # error: [invalid-argument-type] "Cannot resolve keyword 'named' into field"
```

The `update_fields` of `save()` name fields of the model:

```py
def _(book: Book):
    book.save(update_fields=["title", "author", "author_id"])  # ok
    book.save(update_fields=["titel"])  # error: [invalid-argument-type] "'titel' is not a field of `Book` that can be updated"

async def _(book: Book):
    await book.asave(update_fields=["titel"])  # error: [invalid-argument-type]
```

Django does not update a primary key, under any of its names:

```py
def _(book: Book):
    book.save(update_fields=["pk"])  # error: [invalid-argument-type]
    book.save(update_fields=["id"])  # error: [invalid-argument-type]
```

That includes a field with `primary_key=True`, the ID attribute of a foreign key that is the primary
key, the link to a concrete parent, and a primary key that the model inherits from an abstract or a
concrete parent:

```py
class Edition(models.Model):
    isbn = models.CharField(max_length=13, primary_key=True)
    title = models.CharField(max_length=200)

class Jacket(models.Model):
    edition = models.OneToOneField(Edition, on_delete=models.CASCADE, primary_key=True)
    color = models.CharField(max_length=10)

class DigitalEdition(Edition):
    size = models.IntegerField()

class Coded(models.Model):
    code = models.CharField(max_length=5, primary_key=True)

    class Meta:
        abstract = True

class Product(Coded):
    label = models.CharField(max_length=10)

def _(edition: Edition, jacket: Jacket, digital: DigitalEdition, product: Product):
    edition.save(update_fields=["title"])  # ok
    edition.save(update_fields=["isbn"])  # error: [invalid-argument-type]

    jacket.save(update_fields=["color"])  # ok
    jacket.save(update_fields=["edition"])  # error: [invalid-argument-type]
    jacket.save(update_fields=["edition_id"])  # error: [invalid-argument-type]

    digital.save(update_fields=["title", "size"])  # ok
    digital.save(update_fields=["edition_ptr"])  # error: [invalid-argument-type]
    digital.save(update_fields=["edition_ptr_id"])  # error: [invalid-argument-type]
    digital.save(update_fields=["isbn"])  # error: [invalid-argument-type]

    product.save(update_fields=["label"])  # ok
    product.save(update_fields=["code"])  # error: [invalid-argument-type]
```

`update()` takes the new field values as keywords, which are checked like the keywords of the
constructor:

```py
reveal_type(Book.objects.filter(title="Dune").update(title="Dune Messiah"))  # revealed: int
Book.objects.update(titel="Dune")  # error: [unknown-argument]

async def _():
    await Book.objects.aupdate(titel="Dune")  # error: [unknown-argument]
```

We only check models that the project defines. An installed app can add relations to its own models
and to other apps' models, which we might not see:

```py
from django.contrib.auth.models import User

User.objects.order_by("nickname")  # ok
```

## Field names of relations

The field names of queryset methods can name the relations of a model. In this section, `Book` has a
foreign key, a relation from another model's foreign key, a one-to-one relation from another model,
and a relation from another model's many-to-many field:

```py
from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    title = models.CharField(max_length=200)
    author = models.ForeignKey(Author, on_delete=models.CASCADE, related_name="books")

class Review(models.Model):
    book = models.ForeignKey(Book, on_delete=models.CASCADE, related_name="reviews", related_query_name="review")
    rating = models.IntegerField()

class Cover(models.Model):
    book = models.OneToOneField(Book, on_delete=models.CASCADE)

class Shelf(models.Model):
    books = models.ManyToManyField(Book)
```

A relation from another model is named in queries by the `related_query_name` of its field, if it
has one, rather than by its `related_name`:

```py
Book.objects.order_by("review__rating")  # ok
Book.objects.order_by("reviews__rating")  # error: [invalid-argument-type] "Cannot resolve keyword 'reviews' into field"
```

`select_related()` also follows a one-to-one relation from another model, but not a relation that
can lead to several rows, such as a many-to-many field or a foreign key from another model. The
error lists the relations that it can follow on the model, or `(none)`:

```py
Book.objects.select_related("cover")  # ok

# error: [invalid-argument-type] "Invalid field name(s) given in select_related: 'reviews'. Choices are: author, cover"
Book.objects.select_related("reviews")
# error: [invalid-argument-type] "Invalid field name(s) given in select_related: 'books'. Choices are: (none)"
Shelf.objects.select_related("books")
# error: [invalid-argument-type] "Non-relational field given in select_related: 'name'. Choices are: (none)"
Author.objects.select_related("name")
```

The `update_fields` of `save()` can name a foreign key, but Django only updates the fields that hold
a value and the forward relations to a single row. It rejects a path, a many-to-many field and a
relation from another model. The names can also be given as a tuple or a set:

```py
def _(book: Book, shelf: Shelf):
    book.save(update_fields=["author"])  # ok
    book.save(update_fields=("author__name",))  # error: [invalid-argument-type]
    book.save(update_fields={"cover"})  # error: [invalid-argument-type] "'cover' is not a field of `Book` that can be updated"
    shelf.save(update_fields=["books"])  # error: [invalid-argument-type] "'books' is not a field of `Shelf` that can be updated"
```

## Field names that we cannot all see

We do not check the field names of a model that a relation might refer to without us knowing it. A
reference to a model of an app that we cannot find might name the model, and so might a
`related_name` with `%(app_label)s`, because we do not know the label of an app:

```py
from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Note(models.Model):
    author = models.ForeignKey("elsewhere.Author", on_delete=models.CASCADE)

class Editor(models.Model):
    name = models.CharField(max_length=100)

class Publication(models.Model):
    editor = models.ForeignKey(Editor, on_delete=models.CASCADE, related_name="%(app_label)s_%(class)ss")

    class Meta:
        abstract = True

class Book(Publication):
    pass

def _():
    Author.objects.order_by("note")  # ok
    Editor.objects.order_by("library_books")  # ok
```

A base class whose type we do not know can add fields too:

```py
from typing import Any

def mixin() -> Any: ...

class Tracked(mixin(), models.Model):
    title = models.CharField(max_length=200)

def _():
    Tracked.objects.order_by("tracked_at")  # ok
```

## Field names in custom querysets

A custom manager or `QuerySet` class can add names to its queries that are not part of its type, for
example with `annotate()` in `get_queryset()`, so we do not check the field names of its queries:

```py
from django.db import models

class StoryQuerySet(models.QuerySet["Story"]):
    def with_rating(self) -> "StoryQuerySet":
        return self.order_by("rating")  # ok

class Story(models.Model):
    title = models.CharField(max_length=200)

    objects = StoryQuerySet.as_manager()

Story.objects.order_by("rating")  # ok
```

Nor do we check a method of the project that overrides one of Django's methods, because it can
accept other names:

```py
from typing import Any, Self

class LabelQuerySet(models.QuerySet["Label"]):
    def order_by(self, *field_names: Any) -> Self:
        return super().order_by(*[name.removeprefix("by_") for name in field_names])

class Label(models.Model):
    text = models.CharField(max_length=100)

    objects = LabelQuerySet.as_manager()

Label.objects.all().order_by("by_text")  # ok
```

## Field names after annotations

`annotate()` and `alias()` add names that the field names of later queryset methods can use, also
when the queryset is stored in a variable:

```py
from django.db import models
from django.db.models import Count

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    title = models.CharField(max_length=200)
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

annotated = Book.objects.annotate(n=Count("author"))
annotated.order_by("-n")  # ok
annotated.order_by("nn")  # error: [invalid-argument-type]

aliased = Book.objects.alias(n=Count("author"))
aliased.order_by("n")  # ok
```

We do not see the names that `extra()` adds, so we do not check the names after it:

```py
extended = Book.objects.extra(select={"is_recent": "id > 100"})
extended.order_by("is_recent")  # ok
```

## Models defined after queries

Module-level code can query models before the module defines its other models. The later models
still take part in the relations of the earlier ones:

```py
from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

Book.objects.all()
Author.objects.all()

class Review(models.Model):
    book = models.ForeignKey(Book, on_delete=models.CASCADE)

def _(book: Book):
    reveal_type(book.review_set.get())  # revealed: Review
```

## Reverse accessors in queries before later models

A module-level query can also go through a reverse accessor before the module defines another model.
The later model still adds its reverse accessor to the earlier one:

```py
from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

Author.objects.get().book_set.all()
Book.objects.get().review_set.all()
reveal_type(Book.objects.get().review_set.all())  # revealed: QuerySet[Review, Review]

class Review(models.Model):
    book = models.ForeignKey(Book, on_delete=models.CASCADE)

def _(author: Author, book: Book):
    reveal_type(author.book_set.get())  # revealed: Book
    reveal_type(book.review_set.get())  # revealed: Review
```
