---------------------- MODULE ConditionalWriteTrace ----------------------
EXTENDS ConditionalWrite, Sequences, TraceLog
VARIABLE traceAt
Event(e) ==
  /\ \/ e.action = "Read" /\ Read(e.writer)
     \/ e.action = "Upload" /\ Upload(e.writer)
     \/ e.action = "Reject" /\ Reject(e.writer)
     \/ e.action = "Commit" /\ Commit(e.writer)
     \/ e.action = "Conflict" /\ Conflict(e.writer)
     \/ e.action = "Refresh" /\ Refresh(e.writer)
     \/ e.action = "FinishConflict" /\ FinishConflict(e.writer)
     \/ e.action = "Reply" /\ Reply(e.writer)
     \/ e.action = "BeforeFailure" /\ BeforeFailure(e.writer)
     \/ e.action = "LoseReply" /\ LoseReply(e.writer)
     \/ e.action = "Retry" /\ Retry(e.writer)
     \/ e.action = "Exhausted" /\ Exhausted(e.writer)
     \/ e.action = "ServiceConflict" /\ ServiceConflict(e.writer)
     \/ e.action = "Stop" /\ Stop(e.writer)
     \/ e.action = "Aux" /\ pc[e.writer] \notin {"done", "stopped"}
        /\ UNCHANGED vars
  /\ head'["x"] = e.head
  /\ seen'[e.writer] = e.seen
  /\ IF "attempt" \in DOMAIN e THEN attempts'[e.writer] = e.attempt ELSE TRUE
TraceInit == Init /\ traceAt = 0
TraceNext == /\ traceAt < Len(TraceLog)
             /\ Event(TraceLog[traceAt + 1])
             /\ traceAt' = traceAt + 1
TraceUnfinished == traceAt < Len(TraceLog)
=============================================================================
