# Django foreign key targets

A relation can name its target model by reference, including a model of another app.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
]
```

## References to models of another app

A reference of the form `"<app label>.<model>"` names a model of another app. The label is by
default the name of the app's package, and we look for the model in the `models` module of a package
with that name:

`library/__init__.py`:

```py
```

`library/models.py`:

```py
from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    isbn = models.CharField(max_length=13, primary_key=True)
```

`reviews/__init__.py`:

```py
```

`reviews/models.py`:

```py
from django.db import models

class Review(models.Model):
    book = models.ForeignKey("library.Book", on_delete=models.CASCADE)
    editor = models.ForeignKey("library.Author", null=True, on_delete=models.SET_NULL)
    readers = models.ManyToManyField("library.Author")

def _(review: Review):
    reveal_type(review.book)  # revealed: Book
    reveal_type(review.book_id)  # revealed: str
    reveal_type(review.editor)  # revealed: Author | None
    reveal_type(review.readers.get())  # revealed: Author
```
