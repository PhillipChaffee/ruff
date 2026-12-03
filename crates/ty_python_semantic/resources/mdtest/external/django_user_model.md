# Django user model

A project names its user model in the `AUTH_USER_MODEL` setting.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
]
```

## User model

`get_user_model()` returns the model named by the `AUTH_USER_MODEL` setting, which is
`django.contrib.auth.models.User` by default. django-stubs declares the user model as
`AbstractBaseUser`, a placeholder that a type checker is expected to refine. When we cannot read the
setting, we use `AbstractUser`, the base class of `User` and of most custom user models. Here the
project has no settings module that we can find:

```py
from django.contrib.auth import get_user_model
from django.contrib.auth.models import AbstractUser
from django.http import HttpRequest

User = get_user_model()
reveal_type(User)  # revealed: type[AbstractUser]
reveal_type(User.objects.create_user("alice"))  # revealed: AbstractUser

def _(user: AbstractUser):
    reveal_type(user.username)  # revealed: str
    reveal_type(user.is_superuser)  # revealed: bool

def _(request: HttpRequest):
    reveal_type(request.user)  # revealed: AbstractUser | AnonymousUser
    reveal_type(request.user.is_superuser)  # revealed: bool

    if request.user.is_authenticated:
        reveal_type(request.user)  # revealed: AbstractUser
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
    reveal_type(user.username)  # revealed: str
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
```

`mysite/settings.py`:

```py
INSTALLED_APPS = ["django.contrib.auth", "django.contrib.contenttypes", "library"]
```

`views.py`:

```py
from django.contrib.auth import get_user_model
from django.http import HttpRequest

reveal_type(get_user_model())  # revealed: type[User]

def _(request: HttpRequest):
    if request.user.is_authenticated:
        reveal_type(request.user)  # revealed: User
```

A relation field of the project can refer to the user model through `settings.AUTH_USER_MODEL`:

`library/__init__.py`:

```py
```

`library/models.py`:

```py
from django.conf import settings
from django.db import models

class Loan(models.Model):
    reader = models.ForeignKey(settings.AUTH_USER_MODEL, on_delete=models.CASCADE, related_name="loans")
```

`loans.py`:

```py
from django.contrib.auth.models import User

from library.models import Loan

def _(loan: Loan, user: User):
    reveal_type(loan.reader)  # revealed: User
    reveal_type(user.loans.get())  # revealed: Loan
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
```

`mysite/settings.py`:

```py
INSTALLED_APPS = ["django.contrib.auth", "django.contrib.contenttypes", "accounts", "library"]
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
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

A relation to `settings.AUTH_USER_MODEL` refers to the custom user model, which gets the reverse
accessor:

`library/__init__.py`:

```py
```

`library/models.py`:

```py
from django.conf import settings
from django.db import models

class Loan(models.Model):
    reader = models.ForeignKey(settings.AUTH_USER_MODEL, on_delete=models.CASCADE, related_name="loans")
```

`loans.py`:

```py
from accounts.models import Member
from library.models import Loan

def _(loan: Loan, member: Member):
    reveal_type(loan.reader)  # revealed: Member
    reveal_type(member.loans.get())  # revealed: Loan
```

### User model set under a condition

When the settings module does not always set `AUTH_USER_MODEL`, we do not know the user model, and
keep `AbstractUser`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`mysite/settings.py`:

```py
import os

INSTALLED_APPS = ["django.contrib.auth", "django.contrib.contenttypes", "accounts"]
if os.environ.get("CUSTOM_USER") is not None:
    AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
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

reveal_type(get_user_model())  # revealed: type[AbstractUser]
```

### User model set in a star-imported module

The settings module can take `AUTH_USER_MODEL` from a module that it star-imports.

#### Set under a condition

When the star-imported module does not always set `AUTH_USER_MODEL`, the settings module does not
always set it either, and we keep `AbstractUser`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`mysite/base.py`:

```py
import os

INSTALLED_APPS = ["django.contrib.auth", "django.contrib.contenttypes", "accounts"]
if os.environ.get("CUSTOM_USER") is not None:
    AUTH_USER_MODEL = "accounts.Member"
```

`mysite/settings.py`:

```py
from .base import *
```

`accounts/__init__.py`:

```py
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

reveal_type(get_user_model())  # revealed: type[AbstractUser]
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
```

`mysite/base.py`:

```py
INSTALLED_APPS = ["django.contrib.auth", "django.contrib.contenttypes", "accounts"]
AUTH_USER_MODEL = "accounts.Member"
```

`mysite/settings.py`:

```py
from .base import *
```

`accounts/__init__.py`:

```py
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
```

`mysite/settings.py`:

```py
import os

INSTALLED_APPS = ["django.contrib.auth", "django.contrib.contenttypes", "accounts"]
if os.environ.get("STAFF_SITE") is not None:
    AUTH_USER_MODEL = "accounts.Staff"
else:
    AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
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

reveal_type(get_user_model())  # revealed: type[AbstractUser]
```

### User model in settings that we cannot fully see

When the settings module can define settings at runtime, we cannot know the user model, and keep
`AbstractUser`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`mysite/settings.py`:

```py
INSTALLED_APPS = ["django.contrib.auth", "django.contrib.contenttypes"]
globals()["DEBUG"] = True
```

`views.py`:

```py
from django.contrib.auth import get_user_model

reveal_type(get_user_model())  # revealed: type[AbstractUser]
```
