# Django many-to-many fields

A `ManyToManyField` relates two models through an intermediate table. An instance reads the field as
a manager for the related model, and the `through` attribute of the field is the model of the
intermediate table.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = ["django-stubs==6.1.3"]
```

## Automatic intermediate model

Django creates the model of the intermediate table when the field has no `through` argument. The
model is named after the model that declares the field and the field:

```py
from django.db import models

class Tag(models.Model):
    pass

class Book(models.Model):
    tags = models.ManyToManyField(Tag)

def _(book: Book):
    reveal_type(book.tags)  # revealed: ManyRelatedManager[Tag, Book_tags]
    reveal_type(book.tags.all())  # revealed: QuerySet[Tag, Tag]

reveal_type(Book.tags.through)  # revealed: type[Book_tags]
```

The automatically created model has a foreign key to each of the two models:

```py
def _(book: Book):
    tagging = book.tags.through.objects.get()
    reveal_type(tagging.book)  # revealed: Book
    reveal_type(tagging.tag)  # revealed: Tag
    reveal_type(tagging.tag_id)  # revealed: int
    reveal_type(tagging.pk)  # revealed: int
    reveal_type(tagging.id)  # revealed: int
```

Like the class of any model, the intermediate model reads each foreign key as a descriptor whose
`field` attribute is the foreign key:

```py
reveal_type(Book.tags.through.book)  # revealed: ForwardManyToOneDescriptor[ForeignKey[Book, Book]]
reveal_type(Book.tags.through.book.field)  # revealed: ForeignKey[Book, Book]
reveal_type(Book.tags.through.tag)  # revealed: ForwardManyToOneDescriptor[ForeignKey[Tag, Tag]]
```

The constructor of the intermediate model takes its foreign keys:

```py
def _(book: Book, tag: Tag):
    tagging = Book.tags.through(book=book, tag=tag)  # ok
    Book.tags.through.objects.bulk_create([tagging])  # ok
```

The `_id` attribute of each foreign key has the type of the primary key of its model:

```py
class Language(models.Model):
    code = models.CharField(max_length=2, primary_key=True)

class Novel(models.Model):
    uuid = models.UUIDField(primary_key=True)
    languages = models.ManyToManyField(Language)

def _(novel: Novel):
    translation = novel.languages.through.objects.get()
    reveal_type(translation.novel_id)  # revealed: UUID
    reveal_type(translation.language_id)  # revealed: str
```

## Relation from a model to itself

For a relation from a model to itself, the foreign keys of the automatic intermediate model are
named `from_<model>` and `to_<model>`:

```py
from django.db import models

class Person(models.Model):
    friends = models.ManyToManyField("self")

def _(person: Person):
    friendship = person.friends.through.objects.get()
    reveal_type(friendship.from_person)  # revealed: Person
    reveal_type(friendship.to_person)  # revealed: Person
```

With `symmetrical=False`, the relation goes one way. This changes only the reverse side of the
relation, not the type of the field:

```py
class Reader(models.Model):
    follows = models.ManyToManyField("self", symmetrical=False)

def _(reader: Reader):
    reveal_type(reader.follows)  # revealed: ManyRelatedManager[Reader, Reader_follows]
```

## Related and intermediate models named by strings

Like the target of a foreign key, the related model and the model of the intermediate table can be
named by strings:

```py
from django.db import models

class Author(models.Model):
    books = models.ManyToManyField("Novel", through="Authorship")

class Novel(models.Model):
    pass

class Authorship(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE)
    novel = models.ForeignKey(Novel, on_delete=models.CASCADE)

def _(author: Author):
    reveal_type(author.books)  # revealed: ManyRelatedManager[Novel, Authorship]
    reveal_type(author.books.first())  # revealed: Novel | None

reveal_type(Author.books.through)  # revealed: type[Authorship]
```

## Intermediate model given by position

`through` is the sixth parameter of `ManyToManyField`, so it can be given by position:

```py
from django.db import models

class Tag(models.Model):
    pass

class Book(models.Model):
    tags = models.ManyToManyField(Tag, None, None, None, None, "Tagging")

class Tagging(models.Model):
    book = models.ForeignKey(Book, on_delete=models.CASCADE)
    tag = models.ForeignKey(Tag, on_delete=models.CASCADE)

def _(book: Book):
    reveal_type(book.tags)  # revealed: ManyRelatedManager[Tag, Tagging]
```

## Related model that does not resolve

A `to` argument that does not name a model class keeps the type that django-stubs gives it. So does
the automatic intermediate model, because Django names its foreign keys after the related model. For
example, `get_user_model()` returns the user model of the project, but django-stubs declares its
return type as `type[AbstractBaseUser]`:

```py
from django.contrib.auth import get_user_model
from django.db import models

class Group(models.Model):
    members = models.ManyToManyField(get_user_model())
    missing = models.ManyToManyField("Missing")

def _(group: Group):
    reveal_type(group.members)  # revealed: ManyRelatedManager[AbstractBaseUser, Any]
    reveal_type(group.missing)  # revealed: ManyRelatedManager[Unknown, Any]
```

## Intermediate model that does not resolve

A `through` argument that does not name a model keeps the type that django-stubs gives it:

```py
from django.db import models

class Tag(models.Model):
    pass

class Course(models.Model):
    tags = models.ManyToManyField(Tag, through="Enrollment")

def _(course: Course):
    reveal_type(course.tags)  # revealed: ManyRelatedManager[Tag, Any]
```

## Not a keyword argument of the constructor

Django prohibits assigning to a many-to-many field, so the model's constructor raises a `TypeError`
for the field's name. The relation is set with the manager's `set()` once the instance is saved:

```py
from django.db import models

class Tag(models.Model):
    pass

class Book(models.Model):
    title = models.CharField(max_length=200)
    tags = models.ManyToManyField(Tag)

Book(title="Dune", tags=[])  # error: [invalid-argument-type]
```

## Creating a related object

`create()` of the manager creates an instance of the related model, and takes the keywords of its
constructor. It also takes the `through_defaults` of the intermediate model:

```py
from django.db import models

class Label(models.Model):
    name = models.CharField(max_length=20)

class Album(models.Model):
    labels = models.ManyToManyField(Label)

def _(album: Album):
    reveal_type(album.labels.create(name="Indie", through_defaults={}))  # revealed: Label
    album.labels.create(nme="Indie")  # error: [invalid-argument-type]
```

## Field of an abstract model

Django creates a many-to-many field of an abstract model on each concrete model that inherits it,
with an intermediate model for that concrete model:

```py
from django.db import models

class Tag(models.Model):
    pass

class Tagged(models.Model):
    tags = models.ManyToManyField(Tag)

    class Meta:
        abstract = True

class Article(Tagged):
    pass

def _(article: Article):
    reveal_type(article.tags)  # revealed: ManyRelatedManager[Tag, Article_tags]

reveal_type(Article.tags.through)  # revealed: type[Article_tags]
```

The abstract model itself has no intermediate model, so the field keeps the type that django-stubs
gives it:

```py
def _(tagged: Tagged):
    reveal_type(tagged.tags)  # revealed: ManyRelatedManager[Tag, Any]
```

## Field of one of Django's abstract models

Django's `User` inherits the `groups` and `user_permissions` fields of the abstract model
`PermissionsMixin`, so each has an intermediate model for `User`, with a foreign key named `user`.
So does a project's user model that inherits from `AbstractUser`:

```py
from django.contrib.auth.models import AbstractUser, Group, User

class Member(AbstractUser):
    pass

def _(user: User, member: Member):
    reveal_type(user.groups)  # revealed: ManyRelatedManager[Group, User_groups]
    reveal_type(member.groups)  # revealed: ManyRelatedManager[Group, Member_groups]

reveal_type(User.groups.through)  # revealed: type[User_groups]
reveal_type(Member.user_permissions.through)  # revealed: type[Member_user_permissions]

def _(user: User):
    membership = User.groups.through.objects.get()
    reveal_type(membership.user)  # revealed: User
    reveal_type(membership.user_id)  # revealed: int
    reveal_type(membership.group)  # revealed: Group
```

## Field of a concrete base

A model that inherits a many-to-many field from a concrete model shares the field and its
intermediate model with that model:

```py
from django.db import models

class Tag(models.Model):
    pass

class Book(models.Model):
    tags = models.ManyToManyField(Tag)

class Novel(Book):
    pass

def _(novel: Novel):
    reveal_type(novel.tags)  # revealed: ManyRelatedManager[Tag, Book_tags]

reveal_type(Novel.tags.through)  # revealed: type[Book_tags]
```

## Field class without type parameters

django-stubs infers the related model from the type parameters of the field class. A subclass of
`ManyToManyField` that does not declare them gets its related model from its first argument. Like
any many-to-many field, it is not a keyword argument of the constructor:

```py
from django.db import models

class Tag(models.Model):
    pass

class TagField(models.ManyToManyField):  # error: [missing-type-argument]
    pass

class Magazine(models.Model):
    tags = TagField("Tag")

def _(magazine: Magazine):
    reveal_type(magazine.tags)  # revealed: ManyRelatedManager[Tag, Magazine_tags]

reveal_type(Magazine.tags.through)  # revealed: type[Magazine_tags]

Magazine(tags=[])  # error: [invalid-argument-type]
```

## Field class with conversion methods

Django reads and writes a many-to-many relation through the intermediate table, never through the
conversion methods of the field. A subclass that defines them still reads as a manager:

```py
from django.db import models

class Tag(models.Model):
    pass

class TagListField(models.ManyToManyField):  # error: [missing-type-argument]
    def to_python(self, value) -> list[str]:
        return value

class Post(models.Model):
    tags = TagListField(Tag)

def _(post: Post):
    reveal_type(post.tags)  # revealed: ManyRelatedManager[Tag, Post_tags]
```
