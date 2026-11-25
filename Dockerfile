FROM python:3.12-slim

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    DATA_DIR=/data \
    FLASK_APP=tack

WORKDIR /app

COPY requirements.txt .
RUN pip install --no-cache-dir -r requirements.txt

COPY tack ./tack
COPY run.py gunicorn.conf.py LICENSE CHANGELOG.md ./

RUN useradd --create-home --uid 1000 tack \
    && mkdir -p /data \
    && chown -R tack:tack /data /app
USER tack

VOLUME /data
EXPOSE 8000

HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
  CMD python -c "import sys,urllib.request; sys.exit(0 if urllib.request.urlopen('http://127.0.0.1:8000/healthz', timeout=4).status == 200 else 1)"

# gevent workers, as many as WEB_WORKERS when Redis carries events between
# them (gunicorn.conf.py).
CMD ["gunicorn", "--config", "gunicorn.conf.py", "tack:create_app()"]
