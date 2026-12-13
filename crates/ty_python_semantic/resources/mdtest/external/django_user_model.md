# Django user model

A project names its user model in the `AUTH_USER_MODEL` setting.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs==6.1.3",
]
```

## User model

`get_user_model()` returns the model named by the `AUTH_USER_MODEL` setting, which is
`django.contrib.auth.models.User` by default. django-stubs declares the user model as
`AbstractBaseUser`, a placeholder that a type checker is expected to refine. When we cannot
determine the user model, we keep that declaration, which every user model satisfies. Here the
project has no settings module that we can find:

```py
from django.contrib.auth import get_user_model
from django.http import HttpRequest

User = get_user_model()
reveal_type(User)  # revealed: type[AbstractBaseUser]

def _(request: HttpRequest):
    reveal_type(request.user)  # revealed: AbstractBaseUser | AnonymousUser

    if request.user.is_authenticated:
        reveal_type(request.user)  # revealed: AbstractBaseUser
```

The project's user model can have fields that `AbstractBaseUser` does not declare, so a call to the
user model accepts any keyword:

```py
User(username="alice", nickname="Al")  # ok
```

The result of `get_user_model()` is a variable, so it cannot be used as a type. mypy reports the
same error, even with the django-stubs plugin:

```py
# error: [invalid-type-form]
def _(user: User):
    reveal_type(user)  # revealed: Unknown
```

Importing the user model for type checking only gives the annotation the real model:

```py
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from django.contrib.auth.models import User as UserModel
else:
    UserModel = get_user_model()

def _(user: UserModel):
    reveal_type(user)  # revealed: User
```

## User model from settings

### Default user model

With a settings module that does not set `AUTH_USER_MODEL`, the user model is Django's `User`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
DEBUG = True
```

`views.py`:

```py
from django.contrib.auth import get_user_model
from django.http import HttpRequest

reveal_type(get_user_model())  # revealed: type[User]
reveal_type(get_user_model().objects.create_user("alice"))  # revealed: User

def _(request: HttpRequest):
    reveal_type(request.user.is_superuser)  # revealed: bool

    if request.user.is_authenticated:
        reveal_type(request.user)  # revealed: User
```

Only the alias `_User` of django-stubs stands for the user model. An alias of the same name in the
project keeps its value:

```py
from typing import TypeAlias

_User: TypeAlias = int

def _(user: _User):
    reveal_type(user)  # revealed: int
```

A relation field of the project can refer to the user model through `settings.AUTH_USER_MODEL`:

`library/__init__.py`:

```py
# empty
```

`library/models.py`:

```py
from django.conf import settings
from django.db import models

class Loan(models.Model):
    reader = models.ForeignKey(settings.AUTH_USER_MODEL, on_delete=models.CASCADE)
```

`loans.py`:

```py
from library.models import Loan

def _(loan: Loan):
    reveal_type(loan.reader)  # revealed: User
```

### Custom user model

`AUTH_USER_MODEL` names a custom user model as `"<app label>.<model>"`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser
from django.db import models

class Member(AbstractUser):
    nickname = models.CharField(max_length=50)
```

`views.py`:

```py
from django.contrib.auth import get_user_model
from django.http import HttpRequest

reveal_type(get_user_model())  # revealed: type[Member]

def _(request: HttpRequest):
    reveal_type(request.user)  # revealed: Member | AnonymousUser

    if request.user.is_authenticated:
        reveal_type(request.user.nickname)  # revealed: str
```

A relation to `settings.AUTH_USER_MODEL` refers to the custom user model. For a many-to-many
relation, Django also creates the intermediate model:

`library/__init__.py`:

```py
# empty
```

`library/models.py`:

```py
from django.conf import settings
from django.db import models

class Loan(models.Model):
    reader = models.ForeignKey(settings.AUTH_USER_MODEL, on_delete=models.CASCADE)

class Club(models.Model):
    members = models.ManyToManyField(settings.AUTH_USER_MODEL)
```

`loans.py`:

```py
from library.models import Club, Loan

def _(loan: Loan, club: Club):
    reveal_type(loan.reader)  # revealed: Member
    reveal_type(club.members)  # revealed: ManyRelatedManager[Member, Club_members]
```

The stubs declare `request.user` as the user model or `AnonymousUser`, and Django raises an error
when an `AnonymousUser` is the value of a relation. So `request.user` is accepted as the value of a
relation to the user model only after a check such as `is_authenticated` narrows it:

`borrow.py`:

```py
from django.http import HttpRequest

from library.models import Club, Loan

def _(request: HttpRequest, loan: Loan, club: Club):
    Loan.objects.create(reader=request.user)  # error: [invalid-argument-type] "Expected `Member`, found `Member | AnonymousUser`"
    Loan(reader=request.user)  # error: [invalid-argument-type] "Expected `Member`, found `Member | AnonymousUser`"
    loan.reader = request.user  # error: [invalid-assignment] "Expected `Member | Combinable`, found `Member | AnonymousUser`"
    club.members.add(request.user)  # error: [invalid-argument-type] "Expected `Member | int`, found `Member | AnonymousUser`"

    if request.user.is_authenticated:
        Loan.objects.create(reader=request.user)  # ok
        Loan(reader=request.user)  # ok
        loan.reader = request.user  # ok
        club.members.add(request.user)  # ok
```

### Relation from the user model to itself

The user model can refer to itself through `settings.AUTH_USER_MODEL`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.conf import settings
from django.contrib.auth.models import AbstractUser
from django.db import models

class Member(AbstractUser):
    sponsor = models.ForeignKey(settings.AUTH_USER_MODEL, on_delete=models.PROTECT)

def _(member: Member):
    reveal_type(member.sponsor)  # revealed: Member
```

### Annotated setting

An annotation on the setting does not change the model that it names:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
AUTH_USER_MODEL: str = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[Member]
```

### Other references to models

Only `AUTH_USER_MODEL` of `django.conf.settings` names the user model. Another setting, such as one
that names a swappable model of an app, keeps the type that django-stubs gives it. So does an
attribute `AUTH_USER_MODEL` of another object:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
AUTH_USER_MODEL = "accounts.Member"
LIBRARY_BOOK_MODEL = "library.Book"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`library/__init__.py`:

```py
# empty
```

`library/models.py`:

```py
from django.conf import settings
from django.db import models

class AppSettings:
    AUTH_USER_MODEL: str = "auth.User"

app_settings = AppSettings()

class Book(models.Model):
    pass

class Loan(models.Model):
    book = models.ForeignKey(settings.LIBRARY_BOOK_MODEL, on_delete=models.CASCADE)
    clerk = models.ForeignKey(app_settings.AUTH_USER_MODEL, on_delete=models.CASCADE)

def _(loan: Loan):
    reveal_type(loan.book)  # revealed: Any
    reveal_type(loan.clerk)  # revealed: Any
```

### User model set under a condition

When the settings module does not always set `AUTH_USER_MODEL`, we do not know the user model, and
keep `AbstractBaseUser`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
import os

if os.environ.get("CUSTOM_USER") is not None:
    AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### User model set in a star-imported module

The settings module can take `AUTH_USER_MODEL` from a module that it star-imports.

#### Set under a condition

When the star-imported module does not always set `AUTH_USER_MODEL`, the settings module does not
always set it either, and we keep `AbstractBaseUser`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/base.py`:

```py
import os

if os.environ.get("CUSTOM_USER") is not None:
    AUTH_USER_MODEL = "accounts.Member"
```

`mysite/settings.py`:

```py
from .base import *
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

#### Always set

When the star-imported module always sets `AUTH_USER_MODEL`, we use the model that it names:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/base.py`:

```py
AUTH_USER_MODEL = "accounts.Member"
```

`mysite/settings.py`:

```py
from .base import *
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[Member]
```

#### Star-imported module that we cannot fully see

When the star-imported module can define settings at runtime, so can the settings module, and we
keep `AbstractBaseUser`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/base.py`:

```py
globals()["DEBUG"] = True
AUTH_USER_MODEL = "accounts.Member"
```

`mysite/settings.py`:

```py
from .base import *
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### User model that depends on a condition

Neither do we know the user model when the settings module sets `AUTH_USER_MODEL` to different
models in different branches:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
import os

if os.environ.get("STAFF_SITE") is not None:
    AUTH_USER_MODEL = "accounts.Staff"
else:
    AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass

class Staff(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### User model in settings that we cannot fully see

When the settings module can define settings at runtime, we cannot know the user model, and keep
`AbstractBaseUser`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
globals()["DEBUG"] = True
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### User model that does not resolve

When the model that `AUTH_USER_MODEL` names does not exist, we keep `AbstractBaseUser`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
AUTH_USER_MODEL = "accounts.Missing"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### `manage.py` that does not name a settings module

We only find the settings module through the default that `manage.py` sets. A project that names it
only in the environment has no settings module that we can find:

`manage.py`:

```py
from django.core.management import execute_from_command_line

execute_from_command_line()
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### Settings module that does not resolve

Neither does a project whose `manage.py` names a module that does not exist:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.production")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### Star import that does not resolve

A settings module can also define settings through a star import of a module that we cannot find, so
we keep `AbstractBaseUser`, even though the settings module itself names a user model:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
try:
    from .local import *  # error: [import-not-found]
except ImportError:
    pass

RETRY_LIMIT = 3
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### Module `__getattr__`

A module-level `__getattr__` function can return any setting:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
def __getattr__(name: str) -> int:
    return 0

RETRY_LIMIT = 3
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### `split_settings`

`django-split-settings` executes other files in the namespace of the settings module:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`split_settings/__init__.py`:

```py
# empty
```

`split_settings/tools.py`:

```py
def include(*files: str) -> None: ...
```

`mysite/settings.py`:

```py
from split_settings.tools import include

include("components/base.py")
RETRY_LIMIT = 3
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### `split_settings` imported as a module

The same holds when the settings module imports `split_settings` with an `import` statement:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`split_settings/__init__.py`:

```py
# empty
```

`split_settings/tools.py`:

```py
def include(*files: str) -> None: ...
```

`mysite/settings.py`:

```py
import split_settings.tools

split_settings.tools.include("components/base.py")
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### `setattr`

`setattr()` on the settings module defines a setting by name:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
import sys

setattr(sys.modules[__name__], "RETRY_LIMIT", 3)
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### Alias of `globals`

Calling `globals` under another name also defines settings:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
g = globals
g()["RETRY_LIMIT"] = 3
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### `globals` imported under another name

So does importing `globals` under another name:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
from builtins import globals as namespace

AUTH_USER_MODEL = "accounts.Member"
namespace()["AUTH_USER_MODEL"] = "auth.User"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### `builtins.globals()`

So does calling `globals` through the `builtins` module:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
import builtins

builtins.globals()["RETRY_LIMIT"] = 3
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### `vars()`

At the top level of a module, `vars()` is the namespace of the module, like `globals()`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
vars()["DEBUG"] = True
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### `locals()`

So is `locals()`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
locals()["DEBUG"] = True
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### `exec()`

`exec()` can run the code of another file in the namespace of the settings module:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
with open("local_settings.py") as file:
    exec(file.read())
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### `sys.modules`

`sys.modules` gives access to the settings module itself:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
import sys

sys.modules[__name__].__dict__["DEBUG"] = True
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### `setattr()` on a module from `import_module()`

`setattr()` defines a setting by name, also on a module that `sys.modules` does not provide:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
from importlib import import_module

setattr(import_module(__name__), "DEBUG", True)
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### Module whose name only starts with `split_settings`

Only the `split_settings` package runs other files. A module whose name happens to start the same
way does not hide any settings, so we use the user model that the settings name:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`split_settings_helpers.py`:

```py
# empty
```

`mysite/settings.py`:

```py
import split_settings_helpers

RETRY_LIMIT = 3
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[Member]
```

### Settings module outside the project

We only read a settings module of the project itself, not one that is installed in the environment:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`/.venv/<path-to-site-packages>/mysite/__init__.py`:

```py
# empty
```

`/.venv/<path-to-site-packages>/mysite/settings.py`:

```py
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractBaseUser]
```

### Relation to the user model in settings that we cannot fully see

When we do not know the user model, a relation to `settings.AUTH_USER_MODEL` keeps the type that
django-stubs gives it:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
globals()["DEBUG"] = True
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`blog/__init__.py`:

```py
# empty
```

`blog/models.py`:

```py
from django.conf import settings
from django.db import models

class Post(models.Model):
    author = models.ForeignKey(settings.AUTH_USER_MODEL, on_delete=models.CASCADE)

def _(post: Post):
    reveal_type(post.author)  # revealed: Any
```

### Functions that take the user model

django-stubs also declares parameters with the user model, as in `login()`. When we do not know the
user model, they accept any user model, such as one that only has the fields of `AbstractBaseUser`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
# empty
```

`mysite/settings.py`:

```py
globals()["DEBUG"] = True
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
# empty
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractBaseUser
from django.db import models

class Member(AbstractBaseUser):
    email = models.EmailField(unique=True)

    USERNAME_FIELD = "email"
```

`views.py`:

```py
from django.contrib.auth import login, update_session_auth_hash
from django.contrib.auth.tokens import default_token_generator
from django.http import HttpRequest

from accounts.models import Member

def _(request: HttpRequest, member: Member):
    login(request, member)  # ok
    update_session_auth_hash(request, member)  # ok
    default_token_generator.make_token(member)  # ok
```
