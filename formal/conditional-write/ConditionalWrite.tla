------------------------ MODULE ConditionalWrite ------------------------
EXTENDS Naturals, FiniteSets
CONSTANTS Writers, Expected, Faults, MaxAttempts, FailureBudget
Expectations == [p \in Writers |-> IF p = "c" THEN 2 ELSE 1]
VARIABLES head, pc, seen, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount
vars == <<head, pc, seen, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount>>

Init == /\ head = 1
        /\ pc = [p \in Writers |-> "ready"]
        /\ seen = [p \in Writers |-> 0]
        /\ uploaded = {}
        /\ committed = {}
        /\ acceptedAt = [p \in Writers |-> 0]
        /\ acknowledged = {}
        /\ attempts = [p \in Writers |-> 1]
        /\ failures = 0
        /\ commitCount = [p \in Writers |-> 0]

\* Engine::read_head returns an authenticated head and its matching ETag.
Read(p) == /\ pc[p] = "ready"
           /\ seen' = [seen EXCEPT ![p] = head]
           /\ pc' = [pc EXCEPT ![p] = "checked"]
           /\ UNCHANGED <<head, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount>>
Allowed(p) == seen[p] = Expected[p] \/ "skip-version" \in Faults

\* The local version guard/computation precedes the immutable version upload.
Upload(p) == /\ pc[p] = "checked" /\ Allowed(p)
             /\ uploaded' = uploaded \cup {p}
             /\ pc' = [pc EXCEPT ![p] = "uploaded"]
             /\ UNCHANGED <<head, seen, committed, acceptedAt, acknowledged, attempts, failures, commitCount>>
Reject(p) == /\ pc[p] = "checked" /\ ~Allowed(p)
             /\ pc' = [pc EXCEPT ![p] = "done"]
             /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount>>

\* Backend::put IfMatch is one conditional replacement, separate from upload.
\* For these writers, version stands in for CAS identity; GC is excluded.
Matches(p) == seen[p] = head \/ "skip-cas" \in Faults
              \/ ("drop-retry-guard" \in Faults /\ attempts[p] > 1)
Commit(p) == /\ pc[p] = "uploaded" /\ Matches(p)
             /\ acceptedAt' = [acceptedAt EXCEPT ![p] = head]
             /\ head' = seen[p] + 1
             /\ committed' = committed \cup {p}
             /\ commitCount' = [commitCount EXCEPT ![p] = @ + 1]
             /\ pc' = [pc EXCEPT ![p] = "reply"]
             /\ UNCHANGED <<seen, uploaded, acknowledged, attempts, failures>>
Conflict(p) == /\ pc[p] = "uploaded" /\ ~Matches(p)
               /\ pc' = [pc EXCEPT ![p] = "conflict"]
               /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount>>
\* A losing conditional writer reads the latest version, then returns conflict.
Refresh(p) == /\ pc[p] = "conflict"
              /\ pc' = [pc EXCEPT ![p] = "rejected"]
              /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount>>
FinishConflict(p) == /\ pc[p] = "rejected"
                     /\ pc' = [pc EXCEPT ![p] = "done"]
                     /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount>>
Reply(p) == /\ pc[p] = "reply"
            /\ acknowledged' = acknowledged \cup {p}
            /\ pc' = [pc EXCEPT ![p] = "done"]
            /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt, attempts, failures, commitCount>>


\* SDK retries replay the same prepared request and original conditional ETag.
BeforeFailure(p) == /\ pc[p] = "uploaded" /\ failures < FailureBudget
                    /\ failures' = failures + 1
                    /\ pc' = [pc EXCEPT ![p] = "retry"]
                    /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt,
                                   acknowledged, attempts, commitCount>>
LoseReply(p) == /\ pc[p] = "reply" /\ failures < FailureBudget
                /\ failures' = failures + 1
                /\ pc' = [pc EXCEPT ![p] = "retry"]
                /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt,
                               acknowledged, attempts, commitCount>>
Retry(p) == /\ pc[p] = "retry" /\ attempts[p] < MaxAttempts
            /\ attempts' = [attempts EXCEPT ![p] = @ + 1]
            /\ pc' = [pc EXCEPT ![p] = "uploaded"]
            /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt,
                           acknowledged, failures, commitCount>>
Exhausted(p) == /\ pc[p] = "retry" /\ attempts[p] = MaxAttempts
                /\ pc' = [pc EXCEPT ![p] = "done"]
                /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt,
                               acknowledged, attempts, failures, commitCount>>
\* A service-side 409 can fail before replacement even if our snapshot matches.
ServiceConflict(p) == /\ pc[p] = "uploaded"
                      /\ pc' = [pc EXCEPT ![p] = "conflict"]
                      /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt,
                                     acknowledged, attempts, failures, commitCount>>

\* Cancellation loses only the caller's progress, including a reply after CAS.
Stop(p) == /\ pc[p] \notin {"done", "stopped"}
           /\ pc' = [pc EXCEPT ![p] = "stopped"]
           /\ UNCHANGED <<head, seen, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount>>
AllDone == /\ \A p \in Writers : pc[p] \in {"done", "stopped"}
           /\ UNCHANGED vars
Next == (\E p \in Writers : Read(p) \/ Upload(p) \/ Reject(p) \/ Commit(p)
         \/ Conflict(p) \/ Refresh(p) \/ FinishConflict(p) \/ Reply(p) \/ Stop(p)
         \/ BeforeFailure(p) \/ LoseReply(p) \/ Retry(p) \/ Exhausted(p)
         \/ ServiceConflict(p))
        \/ AllDone

ConditionalCommit == \A p \in committed : acceptedAt[p] = Expected[p]
OneWinner == /\ \A p \in Writers : commitCount[p] <= 1
             /\ \A p, q \in committed : Expected[p] = Expected[q] => p = q
=============================================================================
