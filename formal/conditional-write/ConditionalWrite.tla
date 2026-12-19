------------------------ MODULE ConditionalWrite ------------------------
EXTENDS Naturals, FiniteSets
CONSTANTS Writers, Expected, Faults, MaxAttempts, FailureBudget,
          CatalogueMode, SeparateObjects, MaxRounds
Objects == {"x", "y"}
Target(p) == IF CatalogueMode /\ SeparateObjects /\ p = "b" THEN "y" ELSE "x"
Expectations == [p \in Writers |-> IF ~CatalogueMode /\ p = "c" THEN 2 ELSE 1]
Max(a,b) == IF a >= b THEN a ELSE b
Token(p,r,kind) == <<p,r,kind>>
Seed(o,kind) == <<o,0,kind>>
VARIABLES head, root, pc, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample
vars == <<head, root, pc, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>
Live == liveData \cup {liveHeads[o] : o \in Objects}
Round(p) == IF "reuse-upload" \in Faults THEN 1 ELSE rounds[p]
Data(p) == Token(p,Round(p),"data")
HeadFile(p) == Token(p,Round(p),"head")
Allowed(p) == seen[p] = Expected[p] \/ "skip-version" \in Faults
Matches(p) == (IF CatalogueMode THEN seenRoot[p] = root ELSE seen[p] = head[Target(p)])
              \/ "skip-cas" \in Faults
              \/ ("drop-retry-guard" \in Faults /\ attempts[p] > 1)

Init == /\ head = ([o \in Objects |-> 1])
        /\ root = (1)
        /\ pc = ([p \in Writers |-> "ready"])
        /\ seen = ([p \in Writers |-> 0])
        /\ seenRoot = ([p \in Writers |-> 0])
        /\ seenHeads = ([p \in Writers |-> [o \in Objects |-> 1]])
        /\ uploaded = ({})
        /\ committed = ({})
        /\ acceptedAt = ([p \in Writers |-> 0])
        /\ acknowledged = ({})
        /\ attempts = ([p \in Writers |-> 1])
        /\ failures = (0)
        /\ commitCount = ([p \in Writers |-> 0])
        /\ rounds = ([p \in Writers |-> 1])
        /\ files = ({Seed(o,k) : o \in Objects, k \in {"data","head"}})
        /\ liveData = ({Seed(o,"data") : o \in Objects})
        /\ liveHeads = ([o \in Objects |-> Seed(o,"head")])
        /\ seenData = ([p \in Writers |-> {}])
        /\ seenLiveHeads = ([p \in Writers |-> [o \in Objects |-> Seed(o,"head")]])
        /\ acceptedFile = ([p \in Writers |-> <<"none",0,"data">>])
        /\ gcPc = (IF CatalogueMode THEN "ready" ELSE "done")
        /\ gcRoot = (0)
        /\ gcLive = ({})
        /\ candidates = ({})
        /\ floor = (1)
        /\ peak = (1)
        /\ observerPc = (IF CatalogueMode THEN "ready" ELSE "done")
        /\ sample = (0)

\* The authenticated root snapshot contains policy, version and all references.

Read(p) == /\ pc[p] = "ready"
    /\ seen' = ([seen EXCEPT ![p] = head[Target(p)]])
    /\ seenRoot' = ([seenRoot EXCEPT ![p] = root])
    /\ seenHeads' = ([seenHeads EXCEPT ![p] = head])
    /\ seenData' = ([seenData EXCEPT ![p] = liveData])
    /\ seenLiveHeads' = ([seenLiveHeads EXCEPT ![p] = liveHeads])
    /\ pc' = ([pc EXCEPT ![p] = "checked"])
    /\ floor' = (IF CatalogueMode THEN Max(floor,root) ELSE floor)
    /\ peak' = (IF CatalogueMode THEN Max(peak,root) ELSE peak)
    /\ UNCHANGED <<head, root, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, observerPc, sample>>

\* Immutable payload upload; application retries generate fresh filenames.

Upload(p) == /\ pc[p] = "checked" /\ Allowed(p)
    /\ uploaded' = (uploaded \cup {p})
    /\ files' = (IF CatalogueMode /\ ~("reuse-upload" \in Faults /\ rounds[p] > 1) THEN files \cup {Data(p)} ELSE files)
    /\ pc' = ([pc EXCEPT ![p] = IF CatalogueMode /\ ~("reuse-upload" \in Faults /\ rounds[p] > 1) THEN "payload" ELSE "uploaded"])
    /\ UNCHANGED <<head, root, seen, seenRoot, seenHeads, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

\* Immutable head upload is separate from both payload upload and root CAS.

HeadUpload(p) == /\ CatalogueMode /\ pc[p] = "payload"
    /\ files' = (files \cup {HeadFile(p)})
    /\ pc' = ([pc EXCEPT ![p] = "uploaded"])
    /\ UNCHANGED <<head, root, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

Reject(p) == /\ pc[p] = "checked" /\ ~Allowed(p)
    /\ pc' = ([pc EXCEPT ![p] = "done"])
    /\ UNCHANGED <<head, root, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

\* The root CAS is the sole publication point; it preserves the read snapshot.

Commit(p) == /\ pc[p] = "uploaded" /\ Matches(p)
    /\ acceptedAt' = ([acceptedAt EXCEPT ![p] = head[Target(p)]])
    /\ head' = ([seenHeads[p] EXCEPT ![Target(p)] = seen[p]+1])
    /\ root' = (root+1)
    /\ committed' = (committed \cup {p})
    /\ commitCount' = ([commitCount EXCEPT ![p] = @+1])
    /\ pc' = ([pc EXCEPT ![p] = "reply"])
    /\ liveData' = (IF CatalogueMode THEN seenData[p] \cup {Data(p)} ELSE liveData)
    /\ liveHeads' = (IF CatalogueMode THEN [seenLiveHeads[p] EXCEPT ![Target(p)] = HeadFile(p)] ELSE liveHeads)
    /\ acceptedFile' = ([acceptedFile EXCEPT ![p] = Data(p)])
    /\ UNCHANGED <<seen, seenRoot, seenHeads, uploaded, acknowledged, attempts, failures, rounds, files, seenData, seenLiveHeads, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

Conflict(p) == /\ pc[p] = "uploaded" /\ ~Matches(p)
    /\ pc' = ([pc EXCEPT ![p] = "conflict"])
    /\ UNCHANGED <<head, root, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

Refresh(p) == /\ ~CatalogueMode /\ pc[p] = "conflict"
    /\ pc' = ([pc EXCEPT ![p] = "rejected"])
    /\ UNCHANGED <<head, root, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

FinishConflict(p) == /\ pc[p] = "rejected"
    /\ pc' = ([pc EXCEPT ![p] = "done"])
    /\ UNCHANGED <<head, root, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

\* Root contention retries the application with its original expected object version.

ApplicationRetry(p) == /\ CatalogueMode /\ pc[p] = "conflict" /\ rounds[p] < MaxRounds
    /\ rounds' = ([rounds EXCEPT ![p] = @+1])
    /\ attempts' = ([attempts EXCEPT ![p] = 1])
    /\ pc' = ([pc EXCEPT ![p] = "ready"])
    /\ UNCHANGED <<head, root, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, failures, commitCount, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

ApplicationExhausted(p) == /\ CatalogueMode /\ pc[p] = "conflict" /\ rounds[p] = MaxRounds
    /\ pc' = ([pc EXCEPT ![p] = "done"])
    /\ UNCHANGED <<head, root, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

\* A delayed success reply never lowers an already advanced local floor.

Reply(p) == /\ pc[p] = "reply"
    /\ acknowledged' = (acknowledged \cup {p})
    /\ pc' = ([pc EXCEPT ![p] = "done"])
    /\ floor' = (IF CatalogueMode THEN Max(floor,seenRoot[p]+1) ELSE floor)
    /\ peak' = (IF CatalogueMode THEN Max(peak,seenRoot[p]+1) ELSE peak)
    /\ UNCHANGED <<head, root, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, observerPc, sample>>

BeforeFailure(p) == /\ pc[p] = "uploaded" /\ failures < FailureBudget
    /\ failures' = (failures+1)
    /\ pc' = ([pc EXCEPT ![p] = "retry"])
    /\ UNCHANGED <<head, root, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

LoseReply(p) == /\ pc[p] = "reply" /\ failures < FailureBudget
    /\ failures' = (failures+1)
    /\ pc' = ([pc EXCEPT ![p] = "retry"])
    /\ UNCHANGED <<head, root, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

\* SDK attempts repeat the original root bytes and conditional ETag.

Retry(p) == /\ pc[p] = "retry" /\ attempts[p] < MaxAttempts
    /\ attempts' = ([attempts EXCEPT ![p] = @+1])
    /\ pc' = ([pc EXCEPT ![p] = "uploaded"])
    /\ UNCHANGED <<head, root, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

Exhausted(p) == /\ pc[p] = "retry" /\ attempts[p] = MaxAttempts
    /\ pc' = ([pc EXCEPT ![p] = "done"])
    /\ UNCHANGED <<head, root, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

ServiceConflict(p) == /\ pc[p] = "uploaded"
    /\ pc' = ([pc EXCEPT ![p] = "conflict"])
    /\ UNCHANGED <<head, root, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

Stop(p) == /\ pc[p] \notin {"done","stopped"}
    /\ pc' = ([pc EXCEPT ![p] = "stopped"])
    /\ UNCHANGED <<head, root, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

\* GC snapshots the same root used by writers.

GcRead == /\ gcPc = "ready"
    /\ gcPc' = ("listing")
    /\ gcRoot' = (root)
    /\ gcLive' = (Live)
    /\ UNCHANGED <<head, root, pc, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, candidates, floor, peak, observerPc, sample>>

\* LIST may include uploads made after the snapshot; all ages are eligible here.

GcList == /\ gcPc = "listing"
    /\ gcPc' = ("barrier")
    /\ candidates' = (files \ gcLive)
    /\ UNCHANGED <<head, root, pc, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcRoot, gcLive, floor, peak, observerPc, sample>>

\* Successful GC CAS invalidates every writer based on a pre-LIST snapshot.

GcBarrier == /\ gcPc = "barrier" /\ gcRoot = root
    /\ gcPc' = ("delete")
    /\ root' = (IF "skip-gc-barrier" \in Faults THEN root ELSE root+1)
    /\ floor' = (IF "skip-gc-barrier" \in Faults THEN floor ELSE Max(floor,root+1))
    /\ peak' = (IF "skip-gc-barrier" \in Faults THEN peak ELSE Max(peak,root+1))
    /\ UNCHANGED <<head, pc, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcRoot, gcLive, candidates, observerPc, sample>>

\* A losing GC deletes nothing. One successful or abandoned cycle is bounded.

GcConflict == /\ gcPc = "barrier" /\ gcRoot # root
    /\ gcPc' = ("done")
    /\ UNCHANGED <<head, root, pc, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

GcDelete(f) == /\ gcPc = "delete" /\ f \in candidates
    /\ files' = files \ {f}
    /\ candidates' = candidates \ {f}
    /\ UNCHANGED <<head, root, pc, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, floor, peak, observerPc, sample>>
GcFinish == /\ gcPc = "delete" /\ candidates = {}
    /\ gcPc' = "done"
    /\ UNCHANGED <<head, root, pc, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcRoot, gcLive, candidates, floor, peak, observerPc, sample>>

\* One independent delayed response shares the durable local floor.

ObservationRead == /\ observerPc = "ready"
    /\ sample' = (root)
    /\ observerPc' = ("received")
    /\ UNCHANGED <<head, root, pc, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, floor, peak>>

\* Older responses are rejected/reloaded; they cannot replace a stronger observation.

ObservationAccept == /\ observerPc = "received"
    /\ observerPc' = ("done")
    /\ floor' = (IF sample >= floor \/ "lower-floor" \in Faults THEN sample ELSE floor)
    /\ peak' = (Max(peak,sample))
    /\ UNCHANGED <<head, root, pc, seen, seenRoot, seenHeads, uploaded, committed, acceptedAt, acknowledged, attempts, failures, commitCount, rounds, files, liveData, liveHeads, seenData, seenLiveHeads, acceptedFile, gcPc, gcRoot, gcLive, candidates, sample>>

AllDone == /\ (\A p \in Writers : pc[p] \in {"done","stopped"})
           /\ gcPc = "done" /\ observerPc = "done"
           /\ UNCHANGED vars
Next == (\E p \in Writers : Read(p) \/ Upload(p) \/ HeadUpload(p) \/ Reject(p) \/ Commit(p) \/ Conflict(p) \/ Refresh(p) \/ FinishConflict(p) \/ ApplicationRetry(p) \/ ApplicationExhausted(p) \/ Reply(p) \/ BeforeFailure(p) \/ LoseReply(p) \/ Retry(p) \/ Exhausted(p) \/ ServiceConflict(p) \/ Stop(p))
        \/ GcRead \/ GcList \/ GcBarrier \/ GcConflict \/ (\E f \in candidates : GcDelete(f)) \/ GcFinish \/ ObservationRead \/ ObservationAccept \/ AllDone

ConditionalCommit == \A p \in committed : acceptedAt[p] = Expected[p]
OneWinner == /\ \A p \in Writers : commitCount[p] <= 1
             /\ \A p,q \in committed : (Target(p) = Target(q) /\ Expected[p] = Expected[q]) => p = q
ReferencesExist == Live \subseteq files
CommittedReachable == ~CatalogueMode \/ (\A p \in committed : acceptedFile[p] \in liveData)
AcknowledgedReachable == /\ acknowledged \subseteq committed
                        /\ (~CatalogueMode \/ (\A p \in acknowledged : acceptedFile[p] \in liveData))
AcceptedRevisionsMonotonic == floor = peak
=============================================================================
