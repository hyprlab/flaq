"""Requests to addresses someone outside the server chose, such as the home
named in a passport, made only to public addresses.

Loopback, private, link-local and other addresses that aren't public are
refused on every connection: checked against what the name resolves to, and
again against the address actually connected to, so a name that resolves
one way for the check and another for the connection (DNS rebinding) can't
reach the server's own network. Redirects are not followed.
"""

import ipaddress
import socket

import requests
from requests.adapters import HTTPAdapter
from urllib3.connection import HTTPConnection, HTTPSConnection
from urllib3.connectionpool import HTTPConnectionPool, HTTPSConnectionPool


class PrivateAddress(Exception):
    """The address isn't public. Not an OSError, so urllib3 neither retries
    nor rewraps it."""


def is_private(address: str) -> bool:
    ip = ipaddress.ip_address(address.split("%", 1)[0])
    if ip.version == 6 and ip.ipv4_mapped:
        ip = ip.ipv4_mapped
    return not ip.is_global or ip.is_multicast


class _Guarded:
    def _new_conn(self):
        try:
            found = {
                info[4][0] for info in socket.getaddrinfo(self._dns_host, self.port, type=socket.SOCK_STREAM)
            }
        except socket.gaierror:
            found = set()  # urllib3 reports the failed lookup itself
        if any(is_private(address) for address in found):
            raise PrivateAddress(self.host)
        sock = super()._new_conn()
        if is_private(sock.getpeername()[0]):
            sock.close()
            raise PrivateAddress(self.host)
        return sock


class _GuardedHTTPConnection(_Guarded, HTTPConnection):
    pass


class _GuardedHTTPSConnection(_Guarded, HTTPSConnection):
    pass


class _GuardedHTTPPool(HTTPConnectionPool):
    ConnectionCls = _GuardedHTTPConnection


class _GuardedHTTPSPool(HTTPSConnectionPool):
    ConnectionCls = _GuardedHTTPSConnection


class _GuardedAdapter(HTTPAdapter):
    def init_poolmanager(self, *args, **kwargs):
        super().init_poolmanager(*args, **kwargs)
        self.poolmanager.pool_classes_by_scheme = {"http": _GuardedHTTPPool, "https": _GuardedHTTPSPool}


_public = requests.Session()
_public.mount("http://", _GuardedAdapter())
_public.mount("https://", _GuardedAdapter())


def get(url: str, timeout, private_ok: bool = False) -> requests.Response:
    """GET `url`, refusing an address that isn't public unless `private_ok`
    (one the admin named). A redirect is answered as it came, not followed.
    Raises PrivateAddress or requests.RequestException."""
    if private_ok:
        return requests.get(url, timeout=timeout, allow_redirects=False)
    return _public.get(url, timeout=timeout, allow_redirects=False)
