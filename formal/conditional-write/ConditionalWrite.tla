------------------------ MODULE ConditionalWrite ------------------------
EXTENDS Naturals, FiniteSets
CONSTANTS Writers, Expected, Faults
Expectations == [p \in Writers |-> IF p = "c" THEN 2 ELSE 1]
VARIABLES head, pc, seen, uploaded, committed, acceptedAt, acknowledged
vars == <<head, pc, seen, uploaded, committed, acceptedAt, acknowledged>>

Init == /\ head = 1
        /\ pc = [p \in Writers |-> "ready"]
        /\ seen = [p \in Writers |-> 0]
        /\ uploaded = {}
        /\ committed = {}
        /\ acceptedAt = [p \in Writers |-> 0]
        /\ acknowledged = {}

\* Engine::read_head returns an authenticated head and its matching ETag.
Read(p) == /\ pc[p] = "ready"
           /\ seen' = [seen EXCEPT ![p] = head]
           /\ pc' = [pc EXCEPT ![p] = "checked"]
           /\ UNCHANGED <<head, uploaded, committed, acceptedAt, acknowledged>>
Allowed(p) == seen[p] = Expected[p] \/ "skip-version" \in Faults

\* The local version guard/computation precedes the immutable version upload.
Upload(p) == /\ pc[p] = "checked" /\ Allowed(p)
             /\ uploaded' = uploaded \cup {p}
             /\ pc' = [pc EXCEPT ![p] = "uploaded"]
             /\ UNCHANGED <<head, seen, committed, acceptedAt, acknowledged>>
Reject(p) == /\ pc[p] = "checked" /\ ~Allowed(p)
             /\ pc' = [pc EXCEPT ![p] = "done"]
             /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt, acknowledged>>

\* Backend::put IfMatch is one conditional replacement, separate from upload.
\* For these writers, version stands in for CAS identity; GC is excluded.
Matches(p) == seen[p] = head \/ "skip-cas" \in Faults
Commit(p) == /\ pc[p] = "uploaded" /\ Matches(p)
             /\ acceptedAt' = [acceptedAt EXCEPT ![p] = head]
             /\ head' = seen[p] + 1
             /\ committed' = committed \cup {p}
             /\ pc' = [pc EXCEPT ![p] = "reply"]
             /\ UNCHANGED <<seen, uploaded, acknowledged>>
Conflict(p) == /\ pc[p] = "uploaded" /\ ~Matches(p)
               /\ pc' = [pc EXCEPT ![p] = "conflict"]
               /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt, acknowledged>>
\* A losing conditional writer reads the latest version, then returns conflict.
Refresh(p) == /\ pc[p] = "conflict"
              /\ pc' = [pc EXCEPT ![p] = "rejected"]
              /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt, acknowledged>>
FinishConflict(p) == /\ pc[p] = "rejected"
                     /\ pc' = [pc EXCEPT ![p] = "done"]
                     /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt, acknowledged>>
Reply(p) == /\ pc[p] = "reply"
            /\ acknowledged' = acknowledged \cup {p}
            /\ pc' = [pc EXCEPT ![p] = "done"]
            /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt>>

\* Cancellation loses only the caller's progress, including a reply after CAS.
Stop(p) == /\ pc[p] \notin {"done", "stopped"}
           /\ pc' = [pc EXCEPT ![p] = "stopped"]
           /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt, acknowledged>>
AllDone == /\ \A p \in Writers : pc[p] \in {"done", "stopped"}
           /\ UNCHANGED vars
Next == (\E p \in Writers : Read(p) \/ Upload(p) \/ Reject(p) \/ Commit(p)
         \/ Conflict(p) \/ Refresh(p) \/ FinishConflict(p) \/ Reply(p) \/ Stop(p))
        \/ AllDone

ConditionalCommit == \A p \in committed : acceptedAt[p] = Expected[p]
OneWinner == \A p, q \in committed : Expected[p] = Expected[q] => p = q
=============================================================================
