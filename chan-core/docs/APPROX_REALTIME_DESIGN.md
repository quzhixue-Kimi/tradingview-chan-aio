# Approximate real-time Chan API design

This design adds a separate runtime/API and leaves the existing
`/api/chan/analyze` offline path, database writes, and `chan.py` unchanged.

## Data flow

1. The browser starts a real-time session only while the `Chan Theory` study is
   present. This requires a small frontend lifecycle hook; a Rust-only change
   cannot observe a chart study being added or removed.
2. A dedicated Rust service subscribes to the existing TV WS server and
   receives its history snapshot plus timestamp-keyed bar updates. The TV WS
   protocol does not need to change for the first version.
3. The Rust service maintains an in-memory session per symbol, resolution, and
   analysis configuration. It emits an initial result and subsequent revisions
   through a new WebSocket endpoint. It does not write live results to a DB.
4. The browser updates its real-time overlay by replacing the prior overlay
   state (or stable IDs), since the unfinished bar can revise tail structures.
   Removing the study sends an unsubscribe; the server drops the session when
   its last client leaves.

## Bar and engine state

Use the history snapshot to seed the engine once, then apply only updates. Do
not call `add_bar` repeatedly for the same timestamp: it appends a new input.
For a revised timestamp, restore the engine to its pre-tail snapshot and replay
the replacement bar; a later timestamp commits the preceding bar and starts a
new provisional tail. Verify the precise behavior against `apply_aligned_bar`
and engine snapshot tests before exposing the session API.

The initial history count is a warm-up/context choice, not a per-message
recalculation count. Prefer the same source window/configuration as the offline
baseline when visual parity is important; a current-session-only seed can miss
cross-session structures. Full-history initialization is done once per session,
not for every TV message.

## Deployment

Run two independent service instances behind the DNS/load-balancer endpoint.
Because live sessions initially reside in process memory, use WebSocket-aware
load balancing with sticky routing (or route a session to its owning instance).
Round-robin DNS alone is insufficient: reconnects can land on another host and
lose the in-memory engine. A later design can use a shared pub/sub broker and
deterministic ownership instead. Nginx is optional if another TLS/reverse-proxy
load balancer is used; otherwise configure it to proxy HTTP upgrades and health
checks to both instances. TV WS needs to be reachable by both Rust instances.

## Implementation boundary

Keep the offline `analyze_api.rs` handler and database behavior unchanged.
Add a separate runtime module/binary, protocol types, session manager, and
tests. Frontend changes should be limited to opting into the new endpoint while
the study is enabled and rendering its messages; do not change `chan.py`.

## Current rollout status

This document is the design baseline. The realtime server, live payload
contract, and browser lifecycle integration must be implemented and tested
before deployment; do not deploy the offline `analyze_api` binary as if it
already provides realtime functionality.
