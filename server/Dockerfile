# Built from the repository root: docker build -f server/Dockerfile .
FROM python:3.12-slim

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    DATA_DIR=/data \
    FLASK_APP=flaq

WORKDIR /app

COPY server/requirements.txt .
RUN pip install --no-cache-dir -r requirements.txt

COPY server/flaq ./flaq
COPY server/run.py server/gunicorn.conf.py LICENSE CHANGELOG.md ./

RUN useradd --create-home --uid 1000 flaq \
    && mkdir -p /data \
    && chown -R flaq:flaq /data /app
USER flaq

VOLUME /data
EXPOSE 8000

HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
  CMD python -c "import sys,urllib.request; sys.exit(0 if urllib.request.urlopen('http://127.0.0.1:8000/healthz', timeout=4).status == 200 else 1)"

# gevent workers, as many as WEB_WORKERS when Redis carries events between
# them (gunicorn.conf.py).
CMD ["gunicorn", "--config", "gunicorn.conf.py", "flaq:create_app()"]
