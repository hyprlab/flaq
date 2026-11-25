"""The Encrypted column type: a str in Python, AES-256-GCM ciphertext in the
database. The key comes from the running app (``crypto.keyring()``)."""

from sqlalchemy.types import LargeBinary, TypeDecorator


class Encrypted(TypeDecorator):
    impl = LargeBinary
    cache_ok = True

    def process_bind_param(self, value, dialect):
        if value is None:
            return None
        from ..crypto import keyring

        return keyring().encrypt(value.encode("utf-8"))

    def process_result_value(self, value, dialect):
        if value is None:
            return None
        from ..crypto import keyring

        return keyring().decrypt(bytes(value)).decode("utf-8")
