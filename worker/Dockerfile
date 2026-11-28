# SIMRelay Worker — deploy VM via workerd (runtime Workers open-source, dijalankan
# lewat `wrangler dev` mode lokal). workerd butuh glibc -> Debian, BUKAN alpine.
FROM node:22-bookworm-slim

# workerd butuh CA certificates sistem (tanpa ini: "No CA certificates were loaded")
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*

WORKDIR /app

ENV CI=true \
    WRANGLER_SEND_METRICS=false

COPY package.json package-lock.json ./
RUN npm ci --no-audit --no-fund

COPY . .

EXPOSE 8787
VOLUME /data

CMD ["npx", "wrangler", "dev", "--ip", "0.0.0.0", "--port", "8787", "--persist-to", "/data"]

HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
  CMD node -e "fetch('http://127.0.0.1:8787/v1/health').then(r=>process.exit(r.ok?0:1)).catch(()=>process.exit(1))"
