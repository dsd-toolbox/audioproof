@echo off
rem dsd-measure launcher: runs the command line with the embedded Python that setup installed.
"%~dp0python\python.exe" -c "import sys; from dsd_measure.cli import main; sys.exit(main())" %*
