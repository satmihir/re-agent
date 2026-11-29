# Sign in with ChatGPT

`reagent login` opens OpenAI's approval pages in your browser and prints a
fallback URL. Sign in to ChatGPT, approve the pre-filled **re:agent** app name,
and allow **use your ChatGPT plan**. The local callback page says “Return to
re:agent — you can close this tab.” The terminal shows your email, whether
plan usage is enabled, and the available models. If you decline plan usage,
the login is saved but never used for inference: log in again and allow it,
or use `OPENAI_API_KEY`.

While waiting, Ctrl-C cancels. Over SSH, either forward the displayed callback
port with `ssh -L <port>:127.0.0.1:<port>`, or paste the browser's final
`http://127.0.0.1:<port>/auth/callback?...` address into the terminal, even if
the browser could not load that page. The callback and paste paths use the
same state check; the first valid arrival wins. Stray callbacks return 400;
invalid pasted addresses print a diagnostic and leave the sign-in waiting.
On later logins the saved account is reused; account switching and multiple
profiles are not supported. Logout keeps that registration: sign back in with
the saved account or use `OPENAI_API_KEY`, rather than treating logout as an
account switch.

- `reagent auth status` shows the account, plan permission, token expiry and
  available models, never tokens.
- `reagent logout` revokes the refresh token and clears local tokens, keeping
  the installation and account identity for the next login. If revocation
  cannot be confirmed, disconnect re:agent in ChatGPT settings too.
- Refresh is silent during runs, chats and sub-agents, including across local
  processes. Browser approval does not hold the credential lock or stall
  existing sessions. A started refresh finishes and saves its rotating token
  even when the requesting turn is cancelled, with a separate 30-second bound.
  Credentials live in the user **config** directory as a private (0600),
  atomically written `reagent/chatgpt.json` file, not in the cache.

Without a proxy, the default `auto` mode uses a saved login with plan
permission, on your ChatGPT plan rather than API billing, and uses
`OPENAI_API_KEY` only when there is no usable login. A plan request that fails
does not switch to API-key billing.
`--openai-auth auto|key|chatgpt` (or `REAGENT_OPENAI_AUTH`) selects the mode;
the flag wins over the environment. The existing `API_PROXY_URL` /
`API_PROXY_PROVIDER=openai` path remains keyless: both `auto` and `key` keep
that proxy route, without sending an API key. ChatGPT authentication cannot
be combined with `API_PROXY_URL`. The chat header/status and
`run.started` trace show `key`, `chatgpt` or `proxy` authentication.

**Plus has a five-hour usage limit shared across all apps using the plan;
Pro has no such limit.** Manage usage at
<https://chatgpt.com/settings/usage>. A plan usage-limit error stops the turn
without retrying and leaves the chat resumable; wait for capacity or restart
with `--openai-auth key`. A disconnected or expired connection asks you to
run `reagent login` again. No browser approval is requested during inference.
Only the two documented subscription availability stream errors get default
bounded retries; generic in-stream overloads/rate limits and streams cut off
before their final event still require `--model-retry-window`. A cut-off
stream that is not retried leaves the chat resumable. That opt-in window also retries proven pre-send auth
connection failures (including TLS negotiation and proxy CONNECT failures)
and explicit temporary auth-server responses. An ambiguous
refresh failure after sending is not replayed, even on a later turn: its
rotating token may already have been consumed. Tokens are retained locally,
but the connection is marked as needing `reagent login`.
