# The transport on many threads

How `romevi-quic`'s endpoint shares its work between threads, what holds for one connection
whatever they do, and which test holds each promise. Read it before changing anything under
`crates/romevi-quic/src/endpoint/`.

QUIC itself allows the split: which connection a packet belongs to is the endpoint's knowledge
(`quinn_proto::Endpoint::handle`), and everything else (opening it, acknowledging, sealing, loss,
timers) is the connection's own (`quinn_proto::Connection`).

## Who does what

- **The socket's thread** (`romevi-quic`) reads packets, finds each one's connection, puts it into
  that connection's inbox with the time it was read, and says the connection is wanted. It takes in
  new connections, opens and seals relays' frames, and knows when the socket has room again. It
  opens and seals no connection's packets while lanes serve.
- **A lane** (`romevi-lane-<n>`) serves connections, a few per turn: opens what is in the inbox, runs
  the timer when it is due, hands the datagrams to the server's handler, then seals and sends
  everything the connection has to send, what the handler answered included.
- **A stream may be fed** (`feed.rs`): the application hands the sending side over with something that
  gives what is next, and the connection's lane writes it with the connection's turns. No thread
  waits on it.
- **An endpoint without lanes** (every game, launcher and tool, and the connection a server dials to
  its relay) uses the same code with the socket's thread as its only lane. It has one thread.
- **Threads that hold a handle** (`Connection`, `Stream`) change their own connection's buffers under
  its lock and say it is wanted. They seal and send nothing themselves.

## What holds for one connection

1. **One thread at a time works on it.** It waits in at most one queue and is served by at most one
   lane (`turn.rs`). Whatever is put there while a lane works on it is seen by that lane or by the
   turn after it, never lost.
2. **Packets are opened in the order they were read from the socket.** The network may reorder
   packets; the server adds nothing to that.
3. **Datagrams reach the handler in the order their packets were opened**, each with the time its
   packet was read, and never two handlers at once for one connection. A handler's answers to one
   connection leave in the order it gave them.
4. **Streams are what QUIC makes them:** complete, in order, and independent of each other. Which
   thread seals them changes nothing.
5. **It may be given to another lane at any moment** without changing 1 to 4: the lane it is queued
   in serves it once more, the next turn is the new lane's.
6. **What came last before it ended is handed on or dropped, never handed on twice**, and nothing of
   it reaches the connection that gets its handle after it. A gone connection is not brought back
   by whoever still says it is wanted.
7. **A seat taken over by a new connection** needs no order between the two: the seat names the
   connection it belongs to, and what still comes on the old one is refused there.

Between two connections there is **no** order, and nothing may rely on one.

## What bounds it

| | Limit | Past it |
|---|---|---|
| Inbox of a connection | `INBOX_PACKETS` packets | the newest are dropped, as on a full network; QUIC sends what matters again and slows down |
| Datagrams not taken yet | the connection's receive buffer (64 KiB on a server) | the oldest are dropped |
| Datagrams not sent yet | the connection's send buffer (64 KiB on a server) | the oldest are dropped: a slow or stuck player loses old views and speech and holds nobody up |
| Datagrams taken of one connection a turn | `DATAGRAMS_A_CONNECTION` | it waits again, behind the lane's others |
| Packets sent of one connection a turn | `SENDS_A_TURN` | the same, so a download leaves room for everyone |
| A fed stream | one piece at a time; the rest stays with the application | a peer that takes nothing for the feed's patience loses the stream |
| A packet the socket had no room for | one per connection | it stays with its connection and goes first when there is room |

## Locks

Taken in this order, never the other way round, and at most one of each kind at a time. A build
with debug assertions checks it at every lock (`order.rs`).

1. **A connection** (`Slot::entry`): its QUIC state and its streams' queues.
2. **The routing** (`Shared::routing`): which connection a packet belongs to, limits per address,
   arrivals, relays' tunnels.
3. **The small ones**: a connection's inbox, a lane's queue and its timers, the commands, the
   connections waiting for room on the socket. Held for a push or a pop.

The socket's thread lets the routing go before it touches any connection. **The handler runs with
none of them held**, so it may send to any connection and take the server's own locks; the server
may take a connection's lock under its world's lock, and never the other way round, because nothing
under these locks calls the application. The last handle of a connection is never dropped under
one: it may end the endpoint, which waits for the socket's thread.

## Sleeping

A lane sleeps on its queue until a connection is put there, or until the first timer among its
connections. It has no timer when it serves nobody. A connection's timer is kept by the lane that
served it last; when it is due that lane says the connection is wanted, wherever it is served by
then.

## The socket's tuning, and plain UDP

The usual socket (`link.rs`, `UdpLink`) is tuned: it sends several datagrams in one call
(segmentation offload), marks packets for congestion (ECN), reads which address a packet came to
(packet info) and keeps the network from fragmenting them, which lets QUIC find the path's MTU.
Some drivers, VPN adapters and routers mishandle part of that, in two ways:

- **The system refuses batched sends** with "invalid argument" (`WSAEINVAL` on Windows,
  `EINVAL` on Unix). The link then sends that batch one datagram at a time and turns batching
  off for good (`batching.rs`): `max_segments` is 1 from then on, so QUIC makes single
  datagrams. If the socket has no room after the first datagram went out, the rest is lost as
  UDP loses packets; a batch is never sent twice. The game's log says it once.
- **The network loses the tuned socket's packets without an error.** A game's connection
  (`romevi_link::connect`, `tries.rs`) is tried on the tuned socket first. When that runs out
  of the connect timeout and the endpoint heard nothing at all (`Endpoint::heard`), it is tried
  once more on a plain socket (`plain_link.rs`, `Endpoint::client_plain_for`); the log says
  which one connected. Once the plain one was needed, later connections of the same game (a
  resume) start there. A refusal, a wrong key, a version answer, any failure after a packet was
  heard, and a server on this PC get no second try. A remote server that is really down so takes
  two timeouts to say so. A connection through a server's router (`punch.rs`) stays on the one
  socket that was punched.

The plain socket gives up batching both ways, ECN and packet info, and path MTU discovery stays
off (`may_fragment` is true), so its packets stay at QUIC's first size.

## Ending

Closing the endpoint closes every connection with its code; the lanes send the last packets
(`Endpoint::wait_idle` waits for that). When the last handle of the endpoint goes, the socket's
thread closes what is left, sends it itself, and wakes everyone who waits; lanes end after the turn
they are in. Nobody waits for a lane to end, so a handler may drop the last handle.

## The tests

| Promise | Test |
|---|---|
| 1 | `turn.rs`: every order of steps of two who want it and two lanes; `lanes/tests.rs` `each_connections_datagrams_stay_in_order_on_many_lanes_and_a_bad_network` |
| 2, 3, 5 | `a_perfect_network_keeps_every_order_while_connections_move` |
| 4, 5 | `downloads_stay_whole_while_their_connections_move` |
| 6 | `a_connection_that_ends_while_its_turn_is_on_leaves_nothing_behind` |
| 7 | the server's `a_dropped_game_takes_its_seat_back_and_a_moved_one_keeps_it` (`net/tests/quic.rs`) and `a_refused_sync_in_a_turn_takes_none_of_the_others_along` (`net/datagrams/tests.rs`) |
| Bounds | `lane.rs` `past_the_most_the_oldest_datagrams_are_dropped`, `a_stuck_reader_holds_nobody_up` |
| Fed streams | `a_fed_stream_carries_every_piece_in_order_and_ends_with_its_feed`, `a_feed_is_dropped_when_its_peer_takes_nothing_or_is_gone`; the server's `a_listening_game_needs_no_thread_and_hears_everything_in_order` |
| Timers | `a_moved_connections_timer_still_fires` |
| Sleeping | `few_connections_wake_one_lane_and_a_panicking_handler_stops_nobody` |
| Ending | `the_lanes_end_with_their_endpoint`, `closing_tells_every_connection_why` |
| Tuning | `batching.rs` `a_refused_batch_goes_out_one_datagram_at_a_time_and_batching_stops`; `plain_link.rs`; `tests/plain.rs` `a_plain_client_connects_and_carries_a_stream_and_datagrams`; romevi-link's `tries.rs` |
| Locks | every test: the order is checked at each lock; `a_handler_may_send_to_every_other_connection_at_once` |
