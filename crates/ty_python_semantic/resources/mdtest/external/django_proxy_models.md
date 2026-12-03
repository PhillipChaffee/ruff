# Django proxy models

A proxy model shares the database table of its concrete parent.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
]
```

## Relations to proxy models

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)

class BookProxy(Book):
    class Meta:
        proxy = True
```

A foreign key to a proxy model returns the proxy model, but accepts any instance of the concrete
model, because Django only checks the concrete model:

```py
class Reader(models.Model):
    favourite = models.ForeignKey(BookProxy, on_delete=models.CASCADE)
    wish = models.ForeignKey("BookProxy", null=True, on_delete=models.SET_NULL, related_name="wishers")

def _(reader: Reader, book: Book):
    reveal_type(reader.favourite)  # revealed: BookProxy
    reveal_type(reader.wish)  # revealed: BookProxy | None

    reader.favourite = book  # ok
    reader.wish = book  # ok
    Reader(favourite=book, wish=book)  # ok
```

Django adds the reverse accessor of such a relation to the concrete model, and the proxy model
inherits it:

```py
def _(book: Book, proxy: BookProxy):
    reveal_type(book.wishers.get())  # revealed: Reader
    reveal_type(proxy.wishers.get())  # revealed: Reader
```

This also holds for a relation to a proxy of a proxy model, and for a many-to-many field:

```py
class BookProxyProxy(BookProxy):
    class Meta:
        proxy = True

class Collector(models.Model):
    pick = models.ForeignKey(BookProxyProxy, on_delete=models.CASCADE, related_name="pickers")
    shelf = models.ManyToManyField(BookProxy, related_name="shelvers")

def _(book: Book, proxy: BookProxy, proxy_proxy: BookProxyProxy):
    reveal_type(book.pickers.get())  # revealed: Collector
    reveal_type(proxy_proxy.pickers.get())  # revealed: Collector
    reveal_type(book.shelvers.get())  # revealed: Collector
    reveal_type(proxy.shelvers.get())  # revealed: Collector
```
