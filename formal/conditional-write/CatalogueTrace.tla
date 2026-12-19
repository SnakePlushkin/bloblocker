------------------------- MODULE CatalogueTrace -------------------------
EXTENDS ConditionalWrite, Sequences, TraceLog
VARIABLE traceAt
Event(e) ==
  /\ \/ e.action = "Read" /\ Read("a")
     \/ e.action = "Upload" /\ Upload("a")
     \/ e.action = "HeadUpload" /\ HeadUpload("a")
     \/ e.action = "Commit" /\ Commit("a")
     \/ e.action = "Conflict" /\ Conflict("a")
     \/ e.action = "ApplicationRetry" /\ ApplicationRetry("a")
     \/ e.action = "Reply" /\ Reply("a")
     \/ e.action = "Stop" /\ Stop("a")
     \/ e.action = "GcRead" /\ GcRead
     \/ e.action = "GcList" /\ GcList
     \/ e.action = "GcBarrier" /\ GcBarrier
     \/ e.action = "GcDelete" /\ GcDelete(e.file)
     \/ e.action = "GcFinish" /\ GcFinish
     \/ e.action = "Aux" /\ pc["a"] \notin {"done","stopped"} /\ UNCHANGED vars
     \/ e.action = "GcAux" /\ gcPc \notin {"done"} /\ UNCHANGED vars
  /\ root' = e.root
  /\ head'["x"] = e.x /\ head'["y"] = e.y
  /\ seen'["a"] = e.seen /\ rounds'["a"] = e.round
TraceInit == Init /\ traceAt = 0
TraceNext == /\ traceAt < Len(TraceLog)
             /\ Event(TraceLog[traceAt + 1])
             /\ traceAt' = traceAt + 1
TraceUnfinished == traceAt < Len(TraceLog)
=============================================================================
