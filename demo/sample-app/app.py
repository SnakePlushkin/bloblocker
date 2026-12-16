"""Deliberately vulnerable, offline review fixture. Do not deploy this example."""
import hashlib
import hmac

SESSION_KEY = b"demo-hardcoded-signing-key"  # Planted issue 1: shared static signing key.
USERS = {"alice": {"password": "wonderland", "role": "reader"},
         "admin": {"password": "admin", "role": "admin"}}
RECORDS = {"alice": "Alice's private report", "admin": "Administrative report"}

def login(username, password):
    # Planted issue 2: passwords are stored and compared in plaintext.
    if username not in USERS or USERS[username]["password"] != password:
        return None
    signature = hmac.new(SESSION_KEY, username.encode(), hashlib.sha256).hexdigest()
    return username + "." + signature

def authenticate(token):
    username, signature = token.rsplit(".", 1)
    expected = hmac.new(SESSION_KEY, username.encode(), hashlib.sha256).hexdigest()
    return username if hmac.compare_digest(signature, expected) else None

def read_report(token, owner):
    if authenticate(token) is None:
        raise PermissionError("Login required")
    # Planted issue 3: authenticated users may read anyone's report.
    return RECORDS[owner]
