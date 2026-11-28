"""Gunicorn settings for the container (the Dockerfile's CMD reads this).

gevent workers, so each one holds thousands of idle sockets. With REDIS_URL
set, events cross between workers and WEB_WORKERS of them run; without it a
second worker would never hear the first one's events, so there is one.
"""

import os

worker_class = "gevent"
worker_connections = int(os.environ.get("WORKER_CONNECTIONS", "2000"))
workers = int(os.environ.get("WEB_WORKERS", "2")) if os.environ.get("REDIS_URL") else 1
bind = "0.0.0.0:8000"
# Long enough for a large upload on a slow line; sockets are not subject to it.
timeout = 300
graceful_timeout = 20
keepalive = 5
accesslog = "-"
access_log_format = '%(h)s "%(r)s" %(s)s %(b)s %(M)sms'


from gunicorn.glogging import Logger  # noqa: E402


class AccessLog(Logger):
    """The access log without the gate's questions, which come every few seconds."""

    def access(self, resp, req, environ, request_time):
        if not environ.get("PATH_INFO", "").startswith("/internal/gate/"):
            super().access(resp, req, environ, request_time)


logger_class = AccessLog
