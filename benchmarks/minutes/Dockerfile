FROM python:3.12.16-slim
ARG NAME
ARG PACKAGES
ENV HF_HOME=/opt/hf HOME=/opt/home HF_HUB_DISABLE_TELEMETRY=1 PIP_NO_CACHE_DIR=1
RUN apt-get update && apt-get install -y --no-install-recommends libgl1 libglib2.0-0 openjdk-21-jre-headless && rm -rf /var/lib/apt/lists/*
RUN pip install --extra-index-url https://download.pytorch.org/whl/cpu $PACKAGES
COPY parse.py minutes.pdf /opt/
# Run the parser once so its models are downloaded into the image.
RUN mkdir -p /opt/home /tmp/out && python -I /opt/parse.py $NAME /opt/minutes.pdf /tmp/out && chmod -R a+rwX /opt
ENV HF_HUB_OFFLINE=1
