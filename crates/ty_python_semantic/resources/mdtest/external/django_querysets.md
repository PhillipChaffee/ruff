# Django query results

Some queryset methods change the type of the rows that a query returns, or add attributes to the
instances of its model.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = ["django-stubs==6.1.3"]
```

## `values_list()`

`values_list()` returns each row as a tuple, or as a single value with `flat=True`. The types follow
the named fields:

```py
from django.db import models

class Article(models.Model):
    title = models.CharField(max_length=100)
    rating = models.IntegerField()

reveal_type(Article.objects.values_list("title", "rating").get())  # revealed: tuple[str, int]
reveal_type(Article.objects.values_list("title", flat=True).get())  # revealed: str
reveal_type(Article.objects.filter(rating=5).values_list("pk").get())  # revealed: tuple[int]
```

The rows keep their declared type when a field is not named by a string literal, and when a name
ends in a transform such as `__length`:

```py
def _(field: str):
    reveal_type(Article.objects.values_list(field).get())  # revealed: Any

reveal_type(Article.objects.values_list("title__length").get())  # revealed: Any
```

With `named=True`, each row is a named tuple:

```py
named_row = Article.objects.values_list("title", "rating", named=True).get()
reveal_type(named_row.title)  # revealed: str
reveal_type(named_row.rating)  # revealed: int
reveal_type(named_row[0])  # revealed: str
```

Django raises a `TypeError` for `flat=True` with more than one field, and for `flat=True` together
with `named=True`:

```py
Article.objects.values_list("title", "rating", flat=True)  # snapshot: invalid-argument-type
```

```snapshot
error[invalid-argument-type]: `values_list()` does not accept `flat=True` with more than one field
  --> src/mdtest_snippet.py:18:48
   |
18 | Article.objects.values_list("title", "rating", flat=True)  # snapshot: invalid-argument-type
   |                                                ^^^^^^^^^
```

```py
Article.objects.values_list("title", flat=True, named=True)  # snapshot: invalid-argument-type
```

```snapshot
error[invalid-argument-type]: `values_list()` does not accept both `flat=True` and `named=True`
  --> src/mdtest_snippet.py:19:38
   |
19 | Article.objects.values_list("title", flat=True, named=True)  # snapshot: invalid-argument-type
   |                                      ^^^^^^^^^
```

Django accepts several fields with `flat=False`, and an unpacked argument that holds no fields:

```py
Article.objects.values_list("title", "rating", flat=False)  # ok

def _(fields: list[str]):
    Article.objects.values_list("title", *fields, flat=True)  # ok
```

Only Django's managers and querysets get these row types. A method with the same name on another
class keeps its declared type, as in mypy:

```py
from typing import Any

class Repository:
    def values_list(self, *fields: str, flat: bool = False, named: bool = False) -> models.QuerySet[Article, Any]:
        raise NotImplementedError

reveal_type(Repository().values_list("title", flat=True))  # revealed: QuerySet[Article, Any]
```

## Relation names in `values_list()`

A relation field names the key that each row stores, not the related object. For a foreign key, this
is the value of `<field>_id`. For a many-to-many field, it is the primary key of the related model,
or `None` for a row without related objects:

```py
from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Tag(models.Model):
    label = models.CharField(max_length=50, primary_key=True)

class Book(models.Model):
    title = models.CharField(max_length=200)
    author = models.ForeignKey(Author, on_delete=models.CASCADE)
    editor = models.ForeignKey(Author, null=True, on_delete=models.SET_NULL, related_name="edited")
    tags = models.ManyToManyField(Tag)

reveal_type(Book.objects.values_list("author", flat=True).get())  # revealed: int
reveal_type(Book.objects.values_list("editor", flat=True).get())  # revealed: int | None
reveal_type(Book.objects.values_list("tags", flat=True).get())  # revealed: str | None

ids: set[int] = set(Book.objects.values_list("author", flat=True))  # ok
```

## Names that Django adds

Django adds `id` to a model without a primary key field, `<field>_id` for each foreign key, and for
each parent in multi-table inheritance the link `<parent>_ptr` and its key `<parent>_ptr_id`:

```py
from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    title = models.CharField(max_length=200)
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

class Ebook(Book):
    url = models.URLField()

reveal_type(Book.objects.values_list("id", "author_id").get())  # revealed: tuple[int, int]
reveal_type(Ebook.objects.values_list("title", "book_ptr", "book_ptr_id").get())  # revealed: tuple[str, int, int]
reveal_type(Ebook.objects.values_list("book_ptr__title", flat=True).get())  # revealed: str
```

## Names that a model does not have

Django raises a `FieldError` for a name that a model does not have. Such a name has the type
`Unknown`, without a diagnostic. A model with a primary key field has no `id`, a many-to-many field
has no `<field>_id`, and Django ignores the fields of a base class that is not a model:

```py
from django.db import models

class Tag(models.Model):
    label = models.CharField(max_length=50, primary_key=True)

class Timestamped:
    created = models.DateTimeField()

class Book(Timestamped, models.Model):
    tags = models.ManyToManyField(Tag)

reveal_type(Tag.objects.values_list("id", flat=True).get())  # revealed: Unknown
reveal_type(Book.objects.values_list("tags_id", flat=True).get())  # revealed: Unknown
reveal_type(Book.objects.values_list("created", flat=True).get())  # revealed: Unknown
```

## Paths through relations

A name can follow forward relations to the fields of other models. The value can be `None` when a
relation on the way is nullable or many-to-many, because a row can have no related object:

```py
from django.db import models

class Writer(models.Model):
    name = models.CharField(max_length=100)

class Topic(models.Model):
    label = models.CharField(max_length=50)

class Column(models.Model):
    title = models.CharField(max_length=100)
    writer = models.ForeignKey(Writer, on_delete=models.CASCADE, related_name="columns")
    editor = models.ForeignKey(Writer, null=True, on_delete=models.SET_NULL, related_name="edited")
    topics = models.ManyToManyField(Topic)

reveal_type(Column.objects.values_list("writer__name", flat=True).get())  # revealed: str
reveal_type(Column.objects.values_list("editor__name", flat=True).get())  # revealed: str | None
reveal_type(Column.objects.values_list("topics__label", flat=True).get())  # revealed: str | None
```

A relation that a model inherits from an abstract model leads to the model that Django resolves its
target for. Here, `"self"` refers to `Category`:

```py
class Node(models.Model):
    parent = models.ForeignKey("self", null=True, on_delete=models.CASCADE)

    class Meta:
        abstract = True

class Category(Node):
    slug = models.SlugField()

reveal_type(Category.objects.values_list("parent__slug", flat=True).get())  # revealed: str | None
```

## Path through a reverse relation

We do not see the relations that other models have to a model, so a path through one has the type
`Unknown`, without a diagnostic:

```py
from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    title = models.CharField(max_length=200)
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

# TODO: Infer `str | None` for a path through the reverse relation `book`.
reveal_type(Author.objects.values_list("book__title", flat=True).get())  # revealed: Unknown
```

## Models of installed packages

The stubs declare the fields of the models of installed packages. A model of the project also has
the fields that it inherits from such a model:

```py
from django.contrib.auth.models import AbstractUser
from django.db import models

class Member(AbstractUser):
    nickname = models.CharField(max_length=50)

reveal_type(Member.objects.values_list("nickname", "username").get())  # revealed: tuple[str, str]
```

A package can add names that its stubs do not declare, so a name that we do not see on its model
keeps the declared type of the rows, instead of `Unknown`:

```py
from django.contrib.auth.models import Group

reveal_type(Group.objects.values_list("name", flat=True).get())  # revealed: str
# TODO: Infer `str` for a path through the relation `user` from `User.groups`.
reveal_type(Group.objects.values_list("user__username", flat=True).get())  # revealed: Any
```

## Overrides of `values_list()`

A `QuerySet` class of the project can override `values_list()`, for example to accept arguments that
Django rejects. We keep the return type that the override declares, and do not check its arguments:

```py
from typing import Any

from django.db import models
from django.db.models.expressions import Combinable

class ArticleQuerySet(models.QuerySet["Article"]):
    def values_list(self, *fields: str | Combinable, flat: bool = False, named: bool = False) -> models.QuerySet["Article", Any]:
        return super().values_list(*fields[:1], flat=flat, named=named)

class Article(models.Model):
    title = models.CharField(max_length=100)
    rating = models.IntegerField()

    objects = ArticleQuerySet.as_manager()
    published = models.Manager.from_queryset(ArticleQuerySet)()

def _(articles: ArticleQuerySet):
    articles.values_list("title", "rating", flat=True)  # ok
    reveal_type(articles.values_list("title", "rating"))  # revealed: QuerySet[Article, Any]
```

A manager runs the method on the `QuerySet` that its `get_queryset()` returns, so the managers that
`as_manager()` and `from_queryset()` create run the override too:

```py
Article.objects.values_list("title", "rating", flat=True)  # ok
reveal_type(Article.objects.values_list("title", "rating"))  # revealed: QuerySet[Article, Any]

Article.published.values_list("title", "rating", flat=True)  # ok
reveal_type(Article.published.values_list("title", "rating"))  # revealed: QuerySet[Article, Any]
```

So does a manager class of the project that overrides `get_queryset()` to return the `QuerySet`:

```py
class NoteQuerySet(models.QuerySet["Note"]):
    def values_list(self, *fields: str | Combinable, flat: bool = False, named: bool = False) -> models.QuerySet["Note", Any]:
        return super().values_list(*fields[:1], flat=flat, named=named)

class NoteManager(models.Manager["Note"]):
    def get_queryset(self) -> NoteQuerySet:
        return NoteQuerySet(self.model, using=self._db)

class Note(models.Model):
    title = models.CharField(max_length=100)
    rating = models.IntegerField()

    objects = NoteManager()

Note.objects.values_list("title", "rating", flat=True)  # ok
reveal_type(Note.objects.values_list("title", "rating"))  # revealed: QuerySet[Note, Any]
```

A manager class of the project can override the method itself, instead of running the method of its
`QuerySet`:

```py
class EssayManager(models.Manager["Essay"]):
    def values_list(self, *fields: str | Combinable, flat: bool = False, named: bool = False) -> models.QuerySet["Essay", Any]:
        return super().values_list(*fields[:1], flat=flat, named=named)

class Essay(models.Model):
    title = models.CharField(max_length=100)
    rating = models.IntegerField()

    objects = EssayManager()

Essay.objects.values_list("title", "rating", flat=True)  # ok
reveal_type(Essay.objects.values_list("title", "rating"))  # revealed: QuerySet[Essay, Any]
```

## Rows of `values()`

`values()` returns each row as a dictionary. The rows keep the stubs' type, `dict[str, Any]`, so a
row can be changed and passed on like any other dictionary:

```py
from typing import Any

from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)

def publish(row: dict[str, Any]) -> None: ...

row = Book.objects.values("title").get()
reveal_type(row)  # revealed: dict[str, Any]
reveal_type(row["title"])  # revealed: Any
row["pages"] = 1  # ok
publish(row)  # ok
```

## Annotations

`annotate()` adds an attribute to each instance in the `QuerySet` for every keyword argument:

```py
from django.db import models
from django.db.models.functions import Length

class Article(models.Model):
    title = models.CharField(max_length=100)

article = Article.objects.annotate(title_length=Length("title")).get()

reveal_type(article.title)  # revealed: str
article.word_count  # error: [missing-attribute]
```

We do not infer the type of an annotation's expression, so the attribute has the type `Any`:

```py
reveal_type(article.title_length)  # revealed: Any
```

Django sets the annotation as a plain attribute of the instance, which code can assign:

```py
article.title_length = 7  # ok
```

The annotated model is still the model, and the other `QuerySet` methods keep the annotations. An
annotation can be named in `values_list()`:

```py
def publish(article: Article) -> None: ...

annotated = Article.objects.annotate(title_length=Length("title")).filter(title_length=7)
for article in annotated.order_by("title"):
    publish(article)  # ok
    reveal_type(article.title_length)  # revealed: Any

reveal_type(annotated.values_list("title").get())  # revealed: tuple[str]
reveal_type(annotated.values_list("title", "title_length").get())  # revealed: tuple[str, Any]
```

An aggregate passed as a positional argument is named after its field and its function, as in
`article__count`:

```py
from django.db.models import Count, Max

class Review(models.Model):
    article = models.ForeignKey(Article, on_delete=models.CASCADE)
    rating = models.IntegerField()

stats = Review.objects.annotate(Count("article"), Max("rating")).get()
reveal_type(stats.article__count)  # revealed: Any
reveal_type(stats.rating__max)  # revealed: Any
```

The type of the aggregate records the name, as the type of its `default_alias`:

```py
reveal_type(Count("article"))  # revealed: Count & <Protocol with members 'default_alias'>
reveal_type(Count("article").default_alias)  # revealed: Literal["article__count"]
```

A relation field next to an annotation in `values_list()` still names the stored key:

```py
reveal_type(Review.objects.annotate(n=Count("id")).values_list("article", "n").get())  # revealed: tuple[int, Any]
```

A subclass of an aggregate that does not set its own `name` is named after the function of the
Django aggregate that it extends:

```py
class DistinctCount(Count):
    pass

def _():
    distinct = Review.objects.annotate(DistinctCount("article")).get()
    reveal_type(distinct.article__count)  # revealed: Any
```

An aggregate of the project that extends `Aggregate` or `BitAggregate` itself gives the name of its
function in its `name` attribute, which we do not read, so the instances get no attribute:

```py
from django.db.models import Aggregate
from django.db.models.aggregates import BitAggregate

class Median(Aggregate):
    name = "Median"

class BitAndAll(BitAggregate):
    name = "BitAndAll"

def _():
    median = Review.objects.annotate(Median("rating")).get()
    # TODO: Infer the attribute `rating__median`, which Django names after `name`.
    reveal_type(median)  # revealed: Review

    bits = Review.objects.annotate(BitAndAll("rating")).get()
    # TODO: Infer the attribute `rating__bitandall`.
    reveal_type(bits)  # revealed: Review
```

Django has no name for an aggregate with a `filter`, and raises a `TypeError` that asks for one, so
the instances get no attribute:

```py
from django.db.models import Q

def _():
    filtered = Review.objects.annotate(Count("article", filter=Q(rating=5))).get()
    filtered.article__count  # error: [missing-attribute]

    by_position = Review.objects.annotate(Count("article", Q(rating=5))).get()
    by_position.article__count  # error: [missing-attribute]
```

`StringAgg` always has a second expression, its delimiter, so Django has no name for it either:

```py
from django.db.models import StringAgg

def _():
    joined = Article.objects.annotate(StringAgg("title", delimiter=", ")).get()
    joined.title__stringagg  # error: [missing-attribute]
```

A custom `QuerySet` class gets the annotations too, and keeps its own methods:

```py
class StoryQuerySet(models.QuerySet["Story"]):
    def published(self) -> "StoryQuerySet":
        return self.filter(title__startswith="A")

class Story(models.Model):
    title = models.CharField(max_length=100)

    objects = StoryQuerySet.as_manager()

story = Story.objects.annotate(title_length=Length("title")).get()
reveal_type(story.title_length)  # revealed: Any

published = Story.objects.published().annotate(title_length=Length("title")).get()
reveal_type(published.title_length)  # revealed: Any

Story.objects.annotate(title_length=Length("title")).published()  # ok
```

In a type annotation, `WithAnnotations` from django-stubs-ext names a model with annotations. The
attributes and their types come from a `TypedDict`:

```py
from typing import TypedDict

from django_stubs_ext import WithAnnotations

class TitleLength(TypedDict):
    title_length: int

def _(article: WithAnnotations[Article, TitleLength]):
    reveal_type(article.title_length)  # revealed: int
    reveal_type(article.title)  # revealed: str
    article.word_count  # error: [missing-attribute]
    article.title_length = 7  # ok
    article.title_length = "seven"  # error: [invalid-assignment]
```

Because the attributes accept writes, their types are invariant, as the value types of a `TypedDict`
are. A model with an `int` annotation is not accepted where one with a `float` annotation is
declared:

```py
class FloatLength(TypedDict):
    title_length: float

def takes_float_length(article: WithAnnotations[Article, FloatLength]) -> None: ...
def _(article: WithAnnotations[Article, TitleLength]):
    takes_float_length(article)  # error: [invalid-argument-type]
```

A method named `annotate` on a class that is not a Django manager or queryset keeps its declared
type:

```py
from typing import Any

class Archive:
    def annotate(self, **kwargs: Any) -> models.QuerySet[Article, Article]:
        raise NotImplementedError

reveal_type(Archive().annotate(title_length=1))  # revealed: QuerySet[Article, Article]
```

## Combining annotated `QuerySet`s

Django combines two `QuerySet`s of the same model with `|`, `&` or `^`, whatever their annotations.
The result is a copy of the left `QuerySet` with its annotations:

```py
from django.db import models
from django.db.models import Count

class Supplier(models.Model):
    name = models.CharField(max_length=100)

plain = Supplier.objects.all()
counted = Supplier.objects.annotate(n=Count("id"))
ranked = Supplier.objects.annotate(rank=Count("id"))

reveal_type((counted | plain).get().n)  # revealed: Any
reveal_type((counted & ranked).get().n)  # revealed: Any
reveal_type((counted ^ ranked).get().n)  # revealed: Any
(counted | ranked).get().rank  # error: [missing-attribute]
reveal_type(plain | counted)  # revealed: QuerySet[Supplier, Supplier]
```

So does a custom `QuerySet` class:

```py
class VendorQuerySet(models.QuerySet["Vendor"]):
    def active(self) -> "VendorQuerySet":
        return self

class Vendor(models.Model):
    objects = VendorQuerySet.as_manager()

reveal_type((Vendor.objects.annotate(n=Count("id")) | Vendor.objects.active()).get().n)  # revealed: Any
Vendor.objects.active() | Vendor.objects.annotate(n=Count("id"))  # ok
```

Django raises a `TypeError` for `QuerySet`s of different models:

```py
class Buyer(models.Model):
    pass

counted | Buyer.objects.all()  # error: [unsupported-operator]
```

The operators of other classes keep their declared types, also for a collection of models:

```py
from collections import Counter

def _(supplier: Supplier):
    reveal_type(Counter([supplier]) & Counter([supplier]))  # revealed: Counter[Supplier]
```

## Another alias named `WithAnnotations`

Only the `WithAnnotations` of django-stubs-ext adds attributes. An alias of the same name from
another module keeps its value:

`own_annotations.py`:

```py
from typing_extensions import TypeAliasType, TypeVar

M = TypeVar("M")
A = TypeVar("A")

WithAnnotations = TypeAliasType("WithAnnotations", M, type_params=(M, A))
```

`main.py`:

```py
from typing import TypedDict

from django.db import models
from own_annotations import WithAnnotations

class Article(models.Model):
    title = models.CharField(max_length=100)

class TitleLength(TypedDict):
    title_length: int

def _(article: WithAnnotations[Article, TitleLength]):
    reveal_type(article)  # revealed: Article
```

## Annotations after `values()`

After `values()`, Django groups the rows by the named fields, and each row has a key for every
annotation:

```py
from django.db import models
from django.db.models import Count

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    title = models.CharField(max_length=200)
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

for row in Book.objects.values("author").annotate(n=Count("id")):
    reveal_type(row)  # revealed: dict[str, Any]
    row["n"]  # ok
```

## Annotations after `values_list()`

After `values_list()`, Django groups the rows by the named fields, and adds a column to each row for
every annotation:

```py
from django.db import models
from django.db.models import Count

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    title = models.CharField(max_length=200)
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

for author_id, n in Book.objects.values_list("author").annotate(n=Count("id")): ...  # ok

reveal_type(Book.objects.values_list("author").annotate(n=Count("id")).get())  # revealed: tuple[int, Any]
```

A named row gets a field for the annotation. Django names the fields of the row only after the
fields of `values_list()`, but the row still has the column, so it can be unpacked:

```py
for title, n in Book.objects.values_list("title", named=True).annotate(n=Count("id")): ...  # ok
```

A flat row is the value of the first column, so it does not change:

```py
reveal_type(Book.objects.values_list("author", flat=True).annotate(n=Count("id")).get())  # revealed: int
```

`alias()` does not select its expression, so the rows keep their columns:

```py
reveal_type(Book.objects.values_list("author").alias(n=Count("id")).get())  # revealed: tuple[int]
```

A flat row whose field holds a tuple keeps its declared type, because the row would look like a row
of several columns to a later `annotate()`:

```py
class PointField(models.Field[tuple[float, float], tuple[float, float]]):
    pass

class Place(models.Model):
    point = PointField()

reveal_type(Place.objects.values_list("point", flat=True).get())  # revealed: Any

for x, y in Place.objects.values_list("point", flat=True).annotate(n=Count("id")): ...  # ok
```

## Prefetched relations

`prefetch_related()` with a `Prefetch` object that has a `to_attr` stores the related objects of a
many-to-many field in a list on each instance:

```py
from django.db import models
from django.db.models import Prefetch

class Author(models.Model):
    name = models.CharField(max_length=100)

class Tag(models.Model):
    name = models.CharField(max_length=50)

class Book(models.Model):
    title = models.CharField(max_length=200)
    author = models.ForeignKey(Author, on_delete=models.CASCADE)
    tags = models.ManyToManyField(Tag)

book = Book.objects.prefetch_related(Prefetch("tags", to_attr="tag_list")).get()
reveal_type(book.tag_list)  # revealed: list[Tag]
reveal_type(book.title)  # revealed: str
```

The `queryset` of the `Prefetch` object can select the related objects, also as instances of a proxy
model:

```py
class Genre(Tag):
    class Meta:
        proxy = True

genres = Genre.objects.filter(name__startswith="sci")
shelved = Book.objects.prefetch_related(Prefetch("tags", queryset=genres, to_attr="genre_list")).get()
reveal_type(shelved.genre_list)  # revealed: list[Genre]
```

Without `to_attr`, Django stores the objects behind the relation's own attribute, and adds no
attribute:

```py
plain = Book.objects.prefetch_related(Prefetch("tags")).get()
plain.tag_list  # error: [missing-attribute]
```

A lookup that spans relations sets the attribute on the related objects at its end, not on the
instances of the `QuerySet`:

```py
class Chapter(models.Model):
    book = models.ForeignKey(Book, on_delete=models.CASCADE)

def _():
    chapter = Chapter.objects.prefetch_related(Prefetch("book__tags", to_attr="tag_list")).get()
    chapter.tag_list  # error: [missing-attribute]
```

A forward foreign key leads to a single object, which Django stores as it is, or `None` if there is
none:

```py
class Review(models.Model):
    book = models.ForeignKey(Book, on_delete=models.CASCADE)
    editor = models.ForeignKey(Author, null=True, on_delete=models.SET_NULL, related_name="+")

def _():
    review = Review.objects.prefetch_related(
        Prefetch("book", to_attr="reviewed_book"),
        Prefetch("editor", to_attr="review_editor"),
    ).get()
    reveal_type(review.reviewed_book)  # revealed: Book
    reveal_type(review.review_editor)  # revealed: Author | None
```

The `queryset` of a `Prefetch` object can leave the related object out, which Django stores as
`None`. The link from a child model to its parent always has one, and a many-to-many field leads to
a list. We do not know what an unknown relation leads to:

```py
class Volume(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE)
    tags = models.ManyToManyField(Tag)

class Audiobook(Volume):
    pass

def _():
    volume = Volume.objects.prefetch_related(
        Prefetch("author", queryset=Author.objects.filter(name="Ann"), to_attr="filtered_author"),
        Prefetch("tags", to_attr="tag_list"),
        Prefetch("unknown", to_attr="mystery"),
    ).get()
    reveal_type(volume.filtered_author)  # revealed: Author | None
    reveal_type(volume.tag_list)  # revealed: list[Tag]
    reveal_type(volume.mystery)  # revealed: Any

    audiobook = Audiobook.objects.prefetch_related(Prefetch("volume_ptr", to_attr="original")).get()
    reveal_type(audiobook.original)  # revealed: Volume
```
