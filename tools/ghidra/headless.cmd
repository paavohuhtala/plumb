@echo off
rem Runs Ghidra's headless analyzer with more memory than analyzeHeadless.bat allows.
rem Usage: set GHIDRA_HOME=<ghidra install> & headless.cmd <project dir> <project name> [analyzeHeadless options]
rem Paths passed to -import and -scriptPath must be absolute.
setlocal
if "%GHIDRA_HOME%" == "" (
	echo GHIDRA_HOME is not set 1>&2
	exit /b 1
)
if "%GHIDRA_MAXMEM%" == "" set GHIDRA_MAXMEM=16G
call "%GHIDRA_HOME%\support\launch.bat" fg jdk Ghidra-Headless "%GHIDRA_MAXMEM%" "-XX:ParallelGCThreads=8 -XX:CICompilerCount=4" ghidra.app.util.headless.AnalyzeHeadless %*
