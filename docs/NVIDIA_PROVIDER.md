# NVIDIA provider

## API compatibility

ISMC uses NVIDIA's OpenAI-compatible Chat Completions endpoint:

- Base URL: https://integrate.api.nvidia.com/v1
- Request: POST /chat/completions
- Streaming: Server-Sent Events (stream: true)
- Tool calls: OpenAI-style tools and tool_choice: auto

Official API reference: https://docs.api.nvidia.com/nim/reference/llm-apis

NVIDIA NIM's API reference documents /v1/chat/completions and streaming support. Hosted API Catalog availability, supported arguments and model behavior can vary by model.

## Credentials

Create an NVIDIA API key through NVIDIA's API Catalog, then export it in the shell:

~~~sh
export NVIDIA_API_KEY="nvapi-..."
~~~

Optional environment variables:

~~~sh
export NVIDIA_MODEL="minimaxai/minimax-m3.1-flash"
export NVIDIA_BASE_URL="https://integrate.api.nvidia.com/v1"
~~~

Do not put real keys in .env, shell scripts, TOML committed to Git, issue reports or logs. .env.example contains placeholders only.

## Curated catalog candidates

The NVIDIA model catalog was checked on 2026-12-19. These entries were presented as Free Endpoint on the coding/model catalog pages at that time:

| Model ID preset | Catalog description |
|---|---|
| minimaxai/minimax-m3.1-flash | MiniMax coding and agentic workflows |
| nvidia/nemotron-3.5-super-vl-120b-a12b | NVIDIA reasoning, coding and tool calling |
| poolside/laguna-xs-2.1 | Poolside agentic coding and terminal tasks |

The current default is minimaxai/minimax-m3.1-flash. Use /models to view presets and /model provider/model-id to change the selected model for the current session.

Catalog labels are not a contractual promise of uptime, per-account availability, rate limits, context size, tool-call support or permanent free access. Check the model's current NVIDIA API Catalog page before use. Never assume that every model supports every OpenAI-compatible parameter.

NVIDIA describes hosted serverless APIs as free for development/testing on catalog pages. Production rights and limits are governed by NVIDIA's current terms and the specific endpoint entitlement. ISMC does not bypass rate limits or rotate credentials to evade quotas.

## Failure behavior

- Non-success HTTP responses are surfaced with a bounded response excerpt.
- Streaming is cancelled when the future is dropped.
- There is no automatic model/account rotation.
- A provider-specific retry/backoff and cooldown policy is tracked in TODO.md.
- Never include bearer tokens in error messages or tracing fields.
