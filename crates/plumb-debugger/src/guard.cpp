// Runs the game's "run tree to completion" with a catch for VM errors.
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
