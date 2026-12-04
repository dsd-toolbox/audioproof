# One command for what a change must pass before it is pushed: make check
# Quiet when green (one line per step); a failing step prints its full output.
PYTHON ?= python3

.PHONY: check lint test
check: lint test
	@echo "check: all steps passed"

lint:
	@out=$$($(PYTHON) -m ruff check src tests 2>&1) && echo "lint: ok" || { echo "$$out"; echo "lint: FAILED"; exit 1; }

# Fast tests only (not marked slow), under a memory cap when a systemd user session works.
test:
	@if command -v systemd-run >/dev/null 2>&1 && systemd-run --user --scope -q true >/dev/null 2>&1; then \
	  run="systemd-run --user --scope -q -p MemoryMax=4G -p MemorySwapMax=0"; else run=""; fi; \
	out=$$($$run $(PYTHON) -m pytest -q -m "not slow" tests 2>&1) && echo "test: ok ($$(echo "$$out" | tail -1))" || { echo "$$out"; echo "test: FAILED"; exit 1; }
