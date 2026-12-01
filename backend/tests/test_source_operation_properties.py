from itertools import product

import pytest

from course_navigator.library import CourseConflict
from course_navigator.source_operations import SourceOperations


def test_source_tickets_match_the_event_history_even_when_old_invalidations_are_pruned():
    actions = ("begin", "x", "y", "finish oldest", "finish newest")
    for trace in product(actions, repeat=5):
        operations = SourceOperations()
        active = []
        started = {}
        for step, action in enumerate(trace):
            if action == "begin":
                ticket = operations.begin()
                started[ticket] = step
                active.append(ticket)
            elif action in {"x", "y"}:
                operations.invalidate({action})
            elif active:
                operations.finish(active.pop(0 if action == "finish oldest" else -1))
            for ticket, start in started.items():
                since_start = trace[start + 1:step + 1]
                for keys in [{"x"}, {"y"}, {"x", "y"}]:
                    if ticket in active and keys.isdisjoint(since_start):
                        operations.check(ticket, keys)
                    else:
                        with pytest.raises(CourseConflict):
                            operations.check(ticket, keys)
