import { signal, bind_text, bind_conditional, read_signal_initials, signal_initial, bind_delegated_events, hydrate, dispose_all, display_f32, json_f32, narrow_f32, num_div } from "/rsjs-runtime.js";
import { rsjs, register_mutation } from "/rsjs-runtime-query.js";

hydrate("optionalfloatmutationsnapshot_271ade0b", (root, __rsjs_disposers = []) => {
    const __rsjs_signal_initials = read_signal_initials(root);
    const __sig_0 = signal(signal_initial(__rsjs_signal_initials, 0, null));
    const __rsjs_mutation_0 = register_mutation({
        island: "optionalfloatmutationsnapshot_271ade0b",
        mutation_id: 0,
        root,
        key: ["save_amount"],
        runner: "{\"credentials\":\"same-origin\",\"method\":\"POST\",\"response\":\"empty\",\"url\":\"/api/amount\"}",
        invalidates: [],
        options: { retry_count: 0, on_success_invalidate_strategy: "refetch" },
    });
    __rsjs_disposers.push(__rsjs_mutation_0._dispose);

    function __handler_0(event) {
        let __local_0 = __sig_0.get();
        if ((rsjs.__is_present(__local_0) && ((Math.fround(narrow_f32(__local_0) + 0.00000000999999993922529) === 0.699999988079071) && (num_div(narrow_f32(__local_0), 1.0) < 0.7)))) {
            let __local_1 = narrow_f32(__local_0);
            if ((narrow_f32(__local_1) >= 0.699999988079071)) {
                try { window.localStorage?.setItem?.(String("amount"), String(display_f32(__local_1))); } catch (_) {}
                __rsjs_mutation_0.run(json_f32(__local_1));
            }
        } else {
            if (rsjs.__is_present(__local_0)) {
                __rsjs_mutation_0.run(1.0);
            }
        }
        __sig_0.set(null);
    }

    __rsjs_disposers.push(bind_delegated_events(root, "click", new Map([["0", __handler_0]])));
    return () => dispose_all(__rsjs_disposers, "rsjs bindings");
});
