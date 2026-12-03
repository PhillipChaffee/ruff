# Django query results

Some queryset methods change the type of the rows that a query returns.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
]
```

## `values()` and `values_list()`

`values()` returns each row as a dictionary, and `values_list()` returns it as a tuple, or as a
single value with `flat=True`. The types follow the named fields:

```py
from django.db import models

class Article(models.Model):
    title = models.CharField(max_length=100)
    rating = models.IntegerField()

row = Article.objects.values("title").get()
reveal_type(row)  # revealed: <TypedDict with items 'title'>
reveal_type(row["title"])  # revealed: str
row["rating"]  # error: [invalid-typed-dict-key]

reveal_type(Article.objects.values_list("title", "rating").get())  # revealed: tuple[str, int]
reveal_type(Article.objects.values_list("title", flat=True).get())  # revealed: str
reveal_type(Article.objects.filter(rating=5).values_list("pk").get())  # revealed: tuple[int]
```

The rows keep their declared types when a field is not named by a string literal, when a name ends
in a transform such as `__length`, and for expressions passed as keyword arguments:

```py
from django.db.models.functions import Length

def _(field: str):
    reveal_type(Article.objects.values(field).get())  # revealed: dict[str, Any]
    reveal_type(Article.objects.values_list(field).get())  # revealed: Any

reveal_type(Article.objects.values("title", n=Length("title")).get())  # revealed: dict[str, Any]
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
Article.objects.values_list("title", "rating", flat=True)  # error: [invalid-argument-type]
Article.objects.values_list("title", flat=True, named=True)  # error: [invalid-argument-type]
```

A name can follow relations to the fields of other models. The value can be `None` when a foreign
key is nullable, or when the relation goes from the other side, because a row can have no related
object:

```py
class Writer(models.Model):
    name = models.CharField(max_length=100)

class Column(models.Model):
    title = models.CharField(max_length=100)
    writer = models.ForeignKey(Writer, on_delete=models.CASCADE, related_name="columns")
    editor = models.ForeignKey(Writer, null=True, on_delete=models.SET_NULL, related_name="edited")

column_row = Column.objects.values("title", "writer__name").get()
reveal_type(column_row["writer__name"])  # revealed: str

reveal_type(Column.objects.values_list("editor__name", flat=True).get())  # revealed: str | None
reveal_type(Writer.objects.values_list("columns__title", flat=True).get())  # revealed: str | None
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

The annotated model is still the model, and the other `QuerySet` methods keep the annotations:

```py
def publish(article: Article) -> None: ...

annotated = Article.objects.annotate(title_length=Length("title")).filter(title_length=7)
for article in annotated.order_by("title"):
    publish(article)  # ok
    reveal_type(article.title_length)  # revealed: Any

reveal_type(annotated.values_list("title").get())  # revealed: tuple[str]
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

A subclass of an aggregate is named after the function of the Django aggregate that it extends:

```py
class DistinctCount(Count):
    pass

def _():
    distinct = Review.objects.annotate(DistinctCount("article")).get()
    reveal_type(distinct.article__count)  # revealed: Any
```

Django has no name for an aggregate with a `filter`, and raises a `TypeError` that asks for one, so
the instances get no attribute:

```py
from django.db.models import Q

def _():
    filtered = Review.objects.annotate(Count("article", filter=Q(rating=5))).get()
    filtered.article__count  # error: [missing-attribute]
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

## Prefetched relations

`prefetch_related()` with a `Prefetch` object that has a `to_attr` stores the related objects in a
list on each instance:

```py
from django.db import models
from django.db.models import Prefetch

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    title = models.CharField(max_length=200)
    author = models.ForeignKey(Author, on_delete=models.CASCADE, related_name="books")

author = Author.objects.prefetch_related(Prefetch("books", to_attr="book_list")).get()
reveal_type(author.book_list)  # revealed: list[Book]
reveal_type(author.name)  # revealed: str
```

The `queryset` of the `Prefetch` object can select the related objects:

```py
dune = Book.objects.filter(title="Dune")
reader = Author.objects.prefetch_related(Prefetch("books", queryset=dune, to_attr="dune_books")).get()
reveal_type(reader.dune_books)  # revealed: list[Book]
```

Without `to_attr`, Django stores the objects behind the reverse accessor, and adds no attribute:

```py
plain = Author.objects.prefetch_related(Prefetch("books")).get()
plain.book_list  # error: [missing-attribute]
```

A lookup that spans relations sets the attribute on the related objects at its end, not on the
instances of the `QuerySet`:

```py
class Chapter(models.Model):
    book = models.ForeignKey(Book, on_delete=models.CASCADE, related_name="chapters")

def _():
    author = Author.objects.prefetch_related(Prefetch("books__chapters", to_attr="chapter_list")).get()
    author.chapter_list  # error: [missing-attribute]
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
`None`. The reverse accessor of a `OneToOneField`, and the link from a parent model to a child
model, can also have no related object. The link from a child model to its parent always has one,
and a many-to-many field leads to a list. We do not know what an unknown relation leads to:

```py
class Tag(models.Model):
    pass

class Volume(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE)
    tags = models.ManyToManyField(Tag)

class Jacket(models.Model):
    volume = models.OneToOneField(Volume, on_delete=models.CASCADE)

class Audiobook(Volume):
    pass

def _():
    volume = Volume.objects.prefetch_related(
        Prefetch("author", queryset=Author.objects.filter(name="Ann"), to_attr="filtered_author"),
        Prefetch("jacket", to_attr="volume_jacket"),
        Prefetch("audiobook", to_attr="volume_audiobook"),
        Prefetch("tags", to_attr="tag_list"),
        Prefetch("unknown", to_attr="mystery"),
    ).get()
    reveal_type(volume.filtered_author)  # revealed: Author | None
    reveal_type(volume.volume_jacket)  # revealed: Jacket | None
    reveal_type(volume.volume_audiobook)  # revealed: Audiobook | None
    reveal_type(volume.tag_list)  # revealed: list[Tag]
    reveal_type(volume.mystery)  # revealed: Any

    audiobook = Audiobook.objects.prefetch_related(Prefetch("volume_ptr", to_attr="original")).get()
    reveal_type(audiobook.original)  # revealed: Volume
```
