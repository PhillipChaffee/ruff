# Django

Django support in ty currently relies on the stubs from [django-stubs]:

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
]
```

## Basic model

Define a basic model by subclassing Django's `Model`:

```py
from datetime import date
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)
    published = models.DateField()
    pages = models.IntegerField()
```

Create an instance of this model:

```py
book = Book(
    title="The Hitchhiker's Guide to the Galaxy",
    published=date(1979, 10, 12),
    pages=180,
)

book.save()
```

Attribute access yields types based on the field definitions:

```py
reveal_type(book.title)  # revealed: str
reveal_type(book.published)  # revealed: date
reveal_type(book.pages)  # revealed: int
```

Attribute assignments are checked against the field's *input* type:

```py
book.title = "The Restaurant at the End of the Universe"
book.pages = 208

book.published = "1980-10-12"

book.pages = models.F("pages") + 1

book.published = 123  # error: [invalid-assignment]
book.pages = None  # error: [invalid-assignment]
```

Fields can be omitted during construction (and assigned before saving), so this is also fine:

```py
Book(
    title="The Hitchhiker's Guide to the Galaxy",
    pages=180,
)
```

Invalid field types lead to a type error:

```py
Book(
    title="The Hitchhiker's Guide to the Galaxy",
    published=123,  # error: [invalid-argument-type]
    pages=180,
)
```

Unrecognized keyword arguments also lead to an error:

```py
Book(
    title="The Hitchhiker's Guide to the Galaxy",
    publised=date(1979, 10, 12),  # error: [unknown-argument]
    pages=180,
)
```

## Nullable fields

`null=True` adds `None` to the field's value type.

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200, null=True)
    pages = models.IntegerField(null=True)

def _(book: Book):
    reveal_type(book.title)  # revealed: str | None
    reveal_type(book.pages)  # revealed: int | None
```

The automatic fields, such as `AutoField`, take their arguments through `*args, **kwargs` in the
stubs, and `null=True` makes them nullable as well. Django's system checks reject such a field
unless it is the primary key (`fields.E100`), and reject a nullable primary key (`fields.E007`)
except on a backend that stores empty strings as `NULL`, such as Oracle:

```py
reveal_type(models.AutoField(primary_key=True, null=True))  # revealed: AutoField[int | str | None, int | None]
```

The value of such a field on a model can be `None`:

```py
class Ticket(models.Model):
    number = models.BigAutoField(primary_key=True, null=True)

def _(ticket: Ticket):
    reveal_type(ticket.number)  # revealed: int | None
```

As for the other fields, only a literal `True` makes an automatic field nullable:

```py
def _(flag: bool):
    reveal_type(models.AutoField(primary_key=True, null=False))  # revealed: AutoField[int | str | None, int]
    reveal_type(models.AutoField(primary_key=True, null=flag))  # revealed: AutoField[int | str | None, int]
```

## Field names

The `name` parameter overrides the name of the attribute:

```py
from django.db import models

class Article(models.Model):
    views = models.IntegerField(name="view_count")

article = Article(view_count=1)

reveal_type(article.view_count)  # revealed: int
article.view_count = 2  # ok
article.view_count = None  # error: [invalid-assignment]

# The original field name is not available as an attribute.
article.views  # error: [missing-attribute]

# This is correct:
Article(view_count=1)

# Using the original attribute name is incorrect.
Article(views=1)  # error: [unknown-argument]
```

A field whose annotation does not match it is renamed in the same way:

```py
class Notice(models.Model):
    # error: [invalid-assignment]
    body: models.CharField | None = models.CharField(max_length=100, name="text", null=True)

def _(notice: Notice):
    reveal_type(notice.text)  # revealed: str | None
    notice.body  # error: [missing-attribute]
```

## Primary keys

### Automatic primary key

Django adds an integer `id` field when no primary key is declared. The `pk` attribute is an alias
for the primary key.

```py
from django.db import models

class Book(models.Model):
    title = models.CharField()

def _(book: Book):
    reveal_type(book.id)  # revealed: int
    reveal_type(book.pk)  # revealed: int
```

Django allows clearing an automatic primary key when copying a model instance.

```py
def _(book: Book, key: int | None):
    book.pk = None
    book.id = None
    reveal_type(book.pk)  # revealed: int
    reveal_type(book.id)  # revealed: int
    book.pk = key
    book.pk = [1]  # error: [invalid-assignment]
    book.id = [1]  # error: [invalid-assignment]
```

A subclass inherits the primary key behavior of its parent.

```py
class Ebook(Book):
    pass

def _(ebook: Ebook):
    reveal_type(ebook.id)  # revealed: int
```

### Custom primary key

An explicit primary key determines the type of `pk` and prevents Django from adding `id`.

```py
from django.db import models

class Book(models.Model):
    isbn = models.CharField(max_length=13, primary_key=True)

def _(book: Book):
    reveal_type(book.isbn)  # revealed: str
    reveal_type(book.pk)  # revealed: str
    book.pk = None  # error: [invalid-assignment]

    # This is an error now, `id` is not created when a custom primary key is defined.
    book.id  # error: [missing-attribute]
```

Subclassing a model with a custom primary key inherits the primary key behavior and does not
introduce an automatic `id` field.

```py
class Ebook(Book):
    pass

def _(ebook: Ebook):
    reveal_type(ebook.isbn)  # revealed: str
    ebook.id  # error: [missing-attribute]
```

### Explicit `id` field

An explicitly declared `id` keeps its field type:

```py
from django.db import models

class Book(models.Model):
    id = models.CharField(max_length=13, primary_key=True)

class Ebook(Book):
    pass

def _(book: Book, ebook: Ebook):
    reveal_type(book.id)  # revealed: str
    reveal_type(ebook.id)  # revealed: str
```

### ForeignKey and OneToOneField as primary keys

When a `OneToOneField` or `ForeignKey` is the primary key, `pk` has the value type of the related
model's primary key. In the following example, `Book.id` is a UUID field, so `Ebook.pk` and
`Review.pk` have type `UUID`, while their `book` attributes have type `Book`.

```py
from django.db import models

class Book(models.Model):
    id = models.UUIDField(primary_key=True)
    isbn = models.CharField(max_length=13, unique=True)

class Ebook(models.Model):
    book = models.OneToOneField(Book, on_delete=models.CASCADE, primary_key=True)

class Review(models.Model):
    book = models.ForeignKey(Book, on_delete=models.CASCADE, primary_key=True)

def _(ebook: Ebook, review: Review):
    reveal_type(ebook.book)  # revealed: Book
    reveal_type(ebook.book_id)  # revealed: UUID
    reveal_type(ebook.pk)  # revealed: UUID
    ebook.id  # error: [missing-attribute]

    reveal_type(review.book)  # revealed: Book
    reveal_type(review.book_id)  # revealed: UUID
    reveal_type(review.pk)  # revealed: UUID
    review.id  # error: [missing-attribute]
```

With `to_field`, both `pk` and `<field>_id` have the referenced field's value type, even when it
differs from the related model's primary key. Here, `to_field="isbn"` makes `pk` and `book_id` have
type `str`, while `Book.pk` still has type `UUID`.

```py
class EbookByIsbn(models.Model):
    book = models.OneToOneField(Book, to_field="isbn", on_delete=models.CASCADE, primary_key=True)

class ReviewByIsbn(models.Model):
    book = models.ForeignKey(Book, to_field="isbn", on_delete=models.CASCADE, primary_key=True)

def _(book: Book, ebook: EbookByIsbn, review: ReviewByIsbn):
    reveal_type(book.pk)  # revealed: UUID

    reveal_type(ebook.book)  # revealed: Book
    reveal_type(ebook.book_id)  # revealed: str
    reveal_type(ebook.pk)  # revealed: str

    reveal_type(review.book)  # revealed: Book
    reveal_type(review.book_id)  # revealed: str
    reveal_type(review.pk)  # revealed: str
```

## Foreign key IDs

### Automatic primary key

A `ForeignKey` field `author` can be used to access the referenced `Author` instance via `.author`.
It also creates an `.author_id` attribute which contains that instance's primary-key value:

```py
from django.db import models

class Author(models.Model):
    pass

class Book(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE)
    editor = models.ForeignKey(to=Author, on_delete=models.SET_NULL, null=True, related_name="edited_books")

def _(book: Book):
    reveal_type(book.author)  # revealed: Author
    reveal_type(book.author_id)  # revealed: int

    reveal_type(book.editor)  # revealed: Author | None
    reveal_type(book.editor_id)  # revealed: int | None

    book.editor = None
    book.author = None  # error: [invalid-assignment]
```

A generic subclass of `ForeignKey` behaves like `ForeignKey`:

```py
class TrackedForeignKey[ST, GT](models.ForeignKey[ST, GT]):
    pass

class Chapter(models.Model):
    book = TrackedForeignKey(Book, on_delete=models.CASCADE)

def _(chapter: Chapter):
    reveal_type(chapter.book)  # revealed: Book
    reveal_type(chapter.book_id)  # revealed: int
```

So does a subclass that does not declare type parameters:

```py
class PlainForeignKey(models.ForeignKey):
    pass

class Page(models.Model):
    book = PlainForeignKey(Book, on_delete=models.CASCADE)
    previous = PlainForeignKey("self", null=True, on_delete=models.SET_NULL)

def _(page: Page):
    reveal_type(page.book)  # revealed: Book
    reveal_type(page.book_id)  # revealed: int
    reveal_type(page.previous)  # revealed: Page | None

    page.book = None  # error: [invalid-assignment]
```

A `ForeignKey` adds a reverse accessor to the related model. By default, its name is the lowercase
source model name followed by `_set`. The `related_name` parameter overrides this name:

```py
def _(author: Author):
    reveal_type(author.book_set.all())  # revealed: QuerySet[Book, Book]
    reveal_type(author.edited_books.all())  # revealed: QuerySet[Book, Book]
```

Setting `related_name="+"` disables the reverse accessor:

```py
class Review(models.Model):
    reviewer = models.ForeignKey(Author, on_delete=models.CASCADE, related_name="+")

def _(author: Author):
    author.review_set  # error: [missing-attribute]
```

### Custom primary key

The type of `<field>_id` follows the related model's primary key, which need not be an integer:

```py
from django.db import models

class Book(models.Model):
    isbn = models.CharField(max_length=13, primary_key=True)

class Review(models.Model):
    book = models.ForeignKey(Book, on_delete=models.CASCADE)

def _(review: Review):
    reveal_type(review.book)  # revealed: Book

    reveal_type(review.book_id)  # revealed: str
```

### Explicit target field

With `to_field`, `<field>_id` contains the value of that field instead of the primary key. In the
following example, the foreign key refers to the `isbn` field, not to `Book`'s primary key (`id`):

```py
from django.db import models

class Book(models.Model):
    id = models.IntegerField(primary_key=True)
    isbn = models.CharField(max_length=13, unique=True)

class Review(models.Model):
    book = models.ForeignKey(Book, to_field="isbn", on_delete=models.CASCADE)

def _(review: Review):
    reveal_type(review.book)  # revealed: Book

    reveal_type(review.book_id)  # revealed: str
```

### String references

The related model can be given as the name of a model in the same module, or as `"self"` for the
model that declares the field:

```py
from django.db import models

class Author(models.Model):
    mentor = models.ForeignKey("self", null=True, on_delete=models.SET_NULL)

class Book(models.Model):
    author = models.ForeignKey("Author", on_delete=models.CASCADE)
    editor = models.ForeignKey("Author", null=True, on_delete=models.SET_NULL)
    cover = models.OneToOneField("Cover", null=True, on_delete=models.SET_NULL)

class Cover(models.Model):
    isbn = models.CharField(max_length=13, primary_key=True)

def _(book: Book, author: Author):
    reveal_type(book.author)  # revealed: Author
    reveal_type(book.editor)  # revealed: Author | None
    reveal_type(author.mentor)  # revealed: Author | None
    reveal_type(book.cover)  # revealed: Cover | None

    book.author = None  # error: [invalid-assignment]
    book.editor = None  # ok
```

The type of `<field>_id` follows the primary key of the related model:

```py
def _(book: Book):
    reveal_type(book.author_id)  # revealed: int
    reveal_type(book.editor_id)  # revealed: int | None
    reveal_type(book.cover_id)  # revealed: str | None
```

We do not resolve the name of something that is not a model, or a reference to an app that we cannot
find. A foreign key declared with `null=True` is still nullable:

```py
class Review(models.Model):
    book = models.ForeignKey("unknown_app.Book", on_delete=models.CASCADE)
    editor = models.ForeignKey("unknown_app.Author", null=True, on_delete=models.SET_NULL)
    missing = models.ForeignKey("Missing", on_delete=models.CASCADE)

def _(review: Review):
    reveal_type(review.book)  # revealed: Any
    reveal_type(review.editor)  # revealed: Any | None
    reveal_type(review.missing)  # revealed: Any
```

## Choices

The `choices` parameter can be used to map the actual stored values for a field to human-readable
labels. Django adds `get_<field>_display()` methods for fields that have `choices` defined:

```py
from django.db import models

class Article(models.Model):
    status = models.CharField(
        max_length=1,
        choices=[("D", "Draft"), ("P", "Published")],
    )
    visibility = models.CharField(
        name="access",
        max_length=1,
        choices=[("P", "Public"), ("R", "Private")],
    )

article = Article(status="P")

reveal_type(article.status)  # revealed: str
reveal_type(article.get_status_display())  # revealed: str
```

An explicit `name` determines the names of generated methods, overriding the assignment name:

```py
reveal_type(article.get_access_display())  # revealed: str

# A `get_<field>_display()` method for the original field name is not available.
article.get_visibility_display()  # error: [missing-attribute]
```

## Date navigation

Django adds `get_next_by_<field>()` and `get_previous_by_<field>()` methods for date fields that do
not have `null=True`. These methods return the next/previous instance of the corresponding model
when ordered by that specific date field:

```py
from django.db import models

class Article(models.Model):
    published = models.DateField()
    updated = models.DateTimeField()
    reviewed = models.DateField(null=True)

def _(article: Article):
    reveal_type(article.get_next_by_published())  # revealed: Article
    reveal_type(article.get_previous_by_published())  # revealed: Article

    # Date fields with `null=True` do not generate these methods.
    article.get_next_by_reviewed()  # error: [missing-attribute]
    article.get_previous_by_reviewed()  # error: [missing-attribute]
```

`DateTimeField` also generates these methods:

```py
def _(article: Article):
    reveal_type(article.get_next_by_updated())  # revealed: Article
    reveal_type(article.get_previous_by_updated())  # revealed: Article
```

Keyword arguments filter the candidate instances:

```py
def _(article: Article):
    reveal_type(article.get_next_by_published(published__year=2026))  # revealed: Article
    reveal_type(article.get_previous_by_published(published__year=2026))  # revealed: Article
```

These methods return `Self`, so when invoked on subclasses, we get back instances of the subclass:

```py
class NewsArticle(Article):
    pass

def _(article: NewsArticle):
    reveal_type(article.get_next_by_published())  # revealed: NewsArticle
    reveal_type(article.get_previous_by_published())  # revealed: NewsArticle
    reveal_type(Article.get_next_by_published(article))  # revealed: NewsArticle
    reveal_type(Article.get_previous_by_published(article))  # revealed: NewsArticle
```

## Abstract models

### Basic

An abstract model provides reusable fields without creating its own database table. Its concrete
subclasses receive an integer primary key unless they declare or inherit an explicit primary key.

```py
from django.db import models

class AbstractBook(models.Model):
    title = models.CharField(max_length=200)

    class Meta:
        abstract = True

class Ebook(AbstractBook):
    file_size = models.IntegerField()

class Book(AbstractBook):
    isbn = models.CharField(max_length=13, primary_key=True)

def _(abstract: AbstractBook, ebook: Ebook, book: Book):
    # Abstract models do not have an automatic primary key.
    abstract.id  # error: [missing-attribute]

    # Concrete models without an explicit primary key have an automatic integer key.
    reveal_type(ebook.id)  # revealed: int
    reveal_type(ebook.pk)  # revealed: int
    reveal_type(ebook.title)  # revealed: str
    reveal_type(ebook.file_size)  # revealed: int

    # The explicit ISBN primary key prevents an automatic `id`.
    book.id  # error: [missing-attribute]
    reveal_type(book.pk)  # revealed: str
    reveal_type(book.title)  # revealed: str
    reveal_type(book.isbn)  # revealed: str
```

### Annotated abstract setting

A bare annotation for `Meta.abstract` does not make a model abstract.

```py
from django.db import models

class Book(models.Model):
    class Meta:
        abstract: bool

def _(book: Book):
    reveal_type(book.id)  # revealed: int
    reveal_type(book.pk)  # revealed: int
```

When an assignment follows the annotation, its value determines whether the model is abstract.

```py
class AbstractBook(models.Model):
    class Meta:
        abstract: bool
        abstract = True

def _(abstract: AbstractBook):
    abstract.id  # error: [missing-attribute]
```

### Inherited Meta configuration

Django resets an abstract model's `Meta.abstract` to `False`. A child that subclasses this `Meta` is
concrete unless it explicitly sets `abstract = True` again.

```py
from django.db import models

class AbstractBook(models.Model):
    class Meta:
        abstract = True

class NotAbstract(AbstractBook):
    class Meta(AbstractBook.Meta):
        ordering = ["id"]

class Abstract(AbstractBook):
    class Meta(AbstractBook.Meta):
        abstract = True

def _(not_abstract: NotAbstract, abstract: Abstract):
    # concrete models have an automatic primary key
    not_abstract.id

    # abstract models do not:
    abstract.id  # error: [missing-attribute]
```

Configuration inherited from an ordinary class retains its `abstract` setting.

```py
class Options:
    abstract = True

class InheritedAbstract(models.Model):
    class Meta(Options):
        pass

def _(abstract: InheritedAbstract):
    abstract.id  # error: [missing-attribute]
```

A model does not inherit the `Meta` class of a concrete parent, and can declare an unrelated one:

```py
class Book(models.Model):
    title = models.CharField(max_length=200)

    class Meta:
        ordering = ["title"]

class Ebook(Book):
    class Meta:  # ok
        ordering = ["-title"]
```

### Multiple inheritance

An abstract base without a primary key does not shadow an inherited `id`, regardless of the base
class order. Regression test for <https://github.com/astral-sh/ty/issues/4822>.

```py
from uuid import uuid4
from django.db import models

class AbstractHasTitle(models.Model):
    title = models.CharField(max_length=200)

    class Meta:
        abstract = True

class AbstractHasId(models.Model):
    id = models.UUIDField(primary_key=True, default=uuid4)

    class Meta:
        abstract = True

class Book1(AbstractHasTitle, AbstractHasId):
    pass

class Book2(AbstractHasId, AbstractHasTitle):
    pass

def _(book1: Book1, book2: Book2):
    reveal_type(book1.id)  # revealed: UUID
    reveal_type(book1.pk)  # revealed: UUID
    reveal_type(book1.title)  # revealed: str

    reveal_type(book2.id)  # revealed: UUID
    reveal_type(book2.pk)  # revealed: UUID
    reveal_type(book2.title)  # revealed: str
```

## Completions for generated members

Completions on a model and its instances include the attributes and methods Django generates,
including those inherited from a base model.

```py
from django.db import models
from ty_extensions import static_assert
from ty_extensions._internal import has_member

class Author(models.Model):
    name = models.CharField(primary_key=True)

class Article(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE)
    status = models.CharField(name="state", choices=[("D", "Draft")])
    published = models.DateField()
    reviewed = models.DateField(null=True)

class NewsArticle(Article):
    pass

def _(article: NewsArticle):
    static_assert(has_member(article, "id"))
    static_assert(has_member(article, "pk"))
    static_assert(has_member(article, "author_id"))
    static_assert(has_member(article, "get_state_display"))
    static_assert(has_member(article, "get_next_by_published"))
    static_assert(has_member(article, "get_previous_by_published"))

    static_assert(has_member(Article, "get_state_display"))
    static_assert(has_member(NewsArticle, "author_id"))

    # The display method uses the explicit field name `state`.
    static_assert(not has_member(article, "get_status_display"))

    # Nullable date fields have no navigation methods.
    static_assert(not has_member(article, "get_next_by_reviewed"))

    # `published` is a date field, so it has no foreign key ID.
    static_assert(not has_member(article, "published_id"))

    # `Author` declares its own primary key, so Django doesn't add an automatic `id`.
    static_assert(not has_member(Author, "id"))
```

[django-stubs]: https://github.com/typeddjango/django-stubs
