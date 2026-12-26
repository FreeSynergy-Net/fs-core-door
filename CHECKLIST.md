# fs-core-door: open cards

- [ ] Card (26.12.2026): the wiring of the door socket takes `peer` and `connection` from the door's OWN measurement of the asking socket and the caller and acting from that peer's seat (`serve_door` does; the real `Seats` and the real `Decider` are not built). A row for the real seats: a request that names another peer or another actor than the socket shows is refused.
- [ ] Card (26.12.2026): persist the rights epoch across restarts (`Minter::new` takes the start epoch; the door keeps it so it never goes back).
- [ ] Card (26.12.2026): key rotation by a door word that a person runs (the public key reaches the clients through the module host at start).
- [ ] Card (26.12.2026): the real `Decider`: the guard chain of operators (`fs-core-door-guard`, `Chain::judge`) plus the read model (a live view per data host, refuse while behind), and the delegated stamp: the decider grants only the intersection of both rights.
- [ ] Card (26.12.2026): a mint rate limit per peer (a prompt-spam and mint-spam guard).
- [ ] Card (26.12.2026): `Sees::allows` as a library of the door client (inputs: the kind's sees rules, the record's facts from the object host, the subject's rights facts from the read model bound to the stamp's epoch; a stale epoch refuses); the object host applies the answer. Rows: projections show each caller only the rows it may see, a trashed join record grants no sight, `Policy::open` is not in a release graph, the fail-closed branches of `names_others`, a stay scan over the ceiling answers unseen.
- [ ] Card (26.12.2026): the door service must send `announce_epoch` to every client at least once per ceiling (15 minutes), or writes close.
- [ ] Card (26.12.2026): open `door.key` relative to the checked folder handle (`openat` on the one directory handle returned by `fs-core-os::open_private_dir`), so a folder swapped for a link between the check and the open cannot pass.
- [ ] Card (26.12.2026): write words take a `WriteGrant` (`Verified::write`): the registry dispatch declares each word read or write and asks for the grant once for every write word.
- [ ] Card (26.12.2026): Windows: the door client builds there (the stamp check is portable), the door service is Unix only (key file rules); the Windows key rules are a card.
- [ ] Card (26.12.2026): the real `Decider` must judge whether the caller may act for the delegated person before any production wiring; no allow-all `Decider` may be public.
- [ ] Card (26.12.2026): `connector::serve` is public in the connector; make it crate-private or door-only so a host cannot serve without the door client's checker.
- [ ] Card (26.12.2026): the peer facts are read in two steps (pid, then start time and owner); read them from one handle so a reused pid cannot pass (F6).
- [ ] Card (26.12.2026): `DoorClient::new` takes the audience as an unchecked `&str`; take the checked `HostName` (F7).
- [ ] Card (26.12.2026): a rate bound per peer on the door socket (connection and mint rate).
- [ ] Card (26.12.2026): commit Cargo.lock after fs-core-value (and fs-core-command, fs-core-code) are published in the index; today a local patch file builds them.
- [ ] Card (26.12.2026): `fs-core-door-guard` module operator time bound is measured, not enforced: a hanging operator stalls the step. The door's wiring needs a real deadline around `Chain::judge` (run the chain off the serving thread with a timeout; a timeout is a refusal).
- [ ] Card (26.12.2026): the outward answer of a refused call stays the ONE equal refusal; `Refused` (operator and code) is for the audit only, never sent to the caller (the exit is the door's).

- [ ] Card (26.12.2026): the real `Seats` fill `Seated::principal` from the door's own record of the seat or session of an AI, machine or run (today only tests do); a seat without such a record gets no stamp. The person named in `delegated` is the one part that comes from the ask body: it passes only when it equals the record, and the real `Decider` must judge "may act for" AND that the person is a PERSON record (a `Reference` has no kind, so today an AI could name a group); the stamp stores that person as the principal. Rows with the real records.
- [ ] Card (26.12.2026): a person acting for ANOTHER person is always refused today (`principal-conflict`); the delegation of a person to a person opens only when the real `Decider` exists and judges "may act for" (the S4 case). An AI, machine or run acts for exactly the person its seat record names; an ask for another person is a conflict.
