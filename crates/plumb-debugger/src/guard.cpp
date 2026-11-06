// Runs the game's "run tree to completion", and single steps of a timed test, with a catch for VM
// errors.
//
// The game raises VM errors as C++ exceptions of type `int` (the error code). Rust can't catch a
// foreign exception, so this shim does: an error inside a test tree comes back as its code instead
// of unwinding into the game's own handler, which would reset the object or open the error dialog.

typedef unsigned char (__thiscall *RunTreeNow)(void *thread, void *table, unsigned stack_object, unsigned tree,
                                               unsigned me, unsigned kind, const unsigned short *args,
                                               unsigned flags, unsigned extra);

// Returns -1 when the tree ran to its exit (the exit in `*result`), the VM error code when one was
// raised, and -2 for any other C++ exception.
extern "C" int __cdecl plumb_run_tree_guarded(void *run_tree_now, void *thread, void *table, unsigned stack_object,
                                              unsigned tree, unsigned me, const unsigned short *args,
                                              unsigned char *result) {
    try {
        *result = ((RunTreeNow)run_tree_now)(thread, table, stack_object, tree, me, 4, args, 0, 0);
        return -1;
    } catch (int code) {
        return code;
    } catch (...) {
        return -2;
    }
}

typedef int (__thiscall *Step)(void *thread, void *frame, int arg);

// Runs one interpreter step of a timed test's thread. Returns the step's result with `*code` = -1,
// or, when the step raised a VM error, 1 (yield) with the code in `*code` (-2 for any other C++
// exception), so the error never reaches the game's tick loop.
extern "C" int __cdecl plumb_step_guarded(void *step, void *thread, void *frame, int arg, int *code) {
    try {
        *code = -1;
        return ((Step)step)(thread, frame, arg);
    } catch (int error) {
        *code = error;
        return 1;
    } catch (...) {
        *code = -2;
        return 1;
    }
}
