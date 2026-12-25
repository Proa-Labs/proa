import { signal, bind_text, bind_conditional, read_signal_initials, signal_initial, signal_initial_float, bind_input, bind_attr, bind_delegated_events, walk_path, hydrate, dispose_all, display_f32, format_text, format_text_attr, json_f32, narrow_f32 } from "/rsjs-runtime.js";

hydrate("formattedfloatsnapshot_1df0f8da", (root, __rsjs_disposers = []) => {
    const __rsjs_signal_initials = read_signal_initials(root);
    const __sig_0 = signal(signal_initial_float(__rsjs_signal_initials, 0, null, true), Math.fround);
    const __sig_1 = signal(signal_initial_float(__rsjs_signal_initials, 1, null, true), Math.fround);
    const __sig_2 = signal(signal_initial_float(__rsjs_signal_initials, 2, null));
    const __sig_3 = signal(signal_initial(__rsjs_signal_initials, 3, null));
    const __sig_4 = signal(signal_initial_float(__rsjs_signal_initials, 4, 10.0));

    function __handler_0(event) {
        let __local_0 = narrow_f32(__sig_0.get());
        if ((narrow_f32(__local_0) >= 0.699999988079071)) {
            try { window.localStorage?.setItem?.(String("current"), String(display_f32(__local_0))); } catch (_) {}
        }
        let __local_1 = narrow_f32(__sig_0.get());
        if ((narrow_f32(__local_1) === 0.699999988079071)) {
            try { window.localStorage?.setItem?.(String("matched"), String(display_f32(__sig_0.get()))); } catch (_) {}
        } else {
            try { window.localStorage?.removeItem?.(String("matched")); } catch (_) {}
        }
        __sig_0.update((__c0) => Math.fround(Math.fround(narrow_f32(__sig_0.get()) + 0.00000005960464477539063) + 0.00000005960464477539063));
        __sig_3.update((__c0) => (__sig_3.get() === false));
    }

    const __node_3 = walk_path(root, [0, 1], "data-rsjs-bind", "3");
    __rsjs_disposers.push(bind_text(__node_3, () => format_text("{:+}", "[{\"align\":0,\"alternate\":false,\"arg\":0,\"domain\":null,\"f32\":true,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":true,\"precision\":null,\"string\":false,\"width\":0,\"zero\":false}]", Math.fround(narrow_f32(__sig_0.get()) - narrow_f32(__sig_1.get()))), [__sig_0, __sig_1]));

    const __node_4 = walk_path(root, [0, 2], "data-rsjs-bind", "4");
    __rsjs_disposers.push(bind_text(__node_4, () => format_text("{:+}", "[{\"align\":0,\"alternate\":false,\"arg\":0,\"domain\":null,\"f32\":true,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":true,\"precision\":null,\"string\":false,\"width\":0,\"zero\":false}]", Math.fround(narrow_f32(__sig_0.get()) + narrow_f32(__sig_1.get()))), [__sig_0, __sig_1]));

    const __node_5 = walk_path(root, [0, 3], "data-rsjs-bind", "5");
    __rsjs_disposers.push(bind_text(__node_5, () => format_text("{:.2}", "[{\"align\":0,\"alternate\":false,\"arg\":0,\"domain\":null,\"f32\":true,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":false,\"precision\":2,\"string\":false,\"width\":0,\"zero\":false}]", (__sig_3.get() ? narrow_f32(__sig_0.get()) : 0.0)), [__sig_3, __sig_0]));

    const __node_6 = walk_path(root, [0, 4], "data-rsjs-bind", "6");
    __rsjs_disposers.push(bind_text(__node_6, () => format_text("{:.9}", "[{\"align\":0,\"alternate\":false,\"arg\":0,\"domain\":null,\"f32\":true,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":false,\"precision\":9,\"string\":false,\"width\":0,\"zero\":false}]", Math.fround(narrow_f32(__sig_0.get()) * Math.fround(0.10000000149011612 + 0.20000000298023224))), [__sig_0]));

    const __node_7 = walk_path(root, [0, 5], "data-rsjs-bind", "7");
    __rsjs_disposers.push(bind_text(__node_7, () => format_text("{:.9}", "[{\"align\":0,\"alternate\":false,\"arg\":0,\"domain\":null,\"f32\":true,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":false,\"precision\":9,\"string\":false,\"width\":0,\"zero\":false}]", (__sig_3.get() ? narrow_f32(__sig_0.get()) : Math.fround(0.10000000149011612 + 0.20000000298023224))), [__sig_3, __sig_0]));

    const __node_8 = walk_path(root, [0, 6], "data-rsjs-bind", "8");
    __rsjs_disposers.push(bind_text(__node_8, () => format_text("{:.2}", "[{\"align\":0,\"alternate\":false,\"arg\":0,\"domain\":null,\"f32\":true,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":false,\"precision\":2,\"string\":false,\"width\":0,\"zero\":false}]", ((narrow_f32(__sig_0.get()) > Math.fround(0.10000000149011612 + 0.20000000298023224)) ? narrow_f32(__sig_0.get()) : 0.0)), [__sig_0]));

    const __node_9 = walk_path(root, [0, 7], "data-rsjs-bind", "9");
    __rsjs_disposers.push(bind_text(__node_9, () => format_text("{:+}", "[{\"align\":0,\"alternate\":false,\"arg\":0,\"domain\":null,\"f32\":true,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":true,\"precision\":null,\"string\":false,\"width\":0,\"zero\":false}]", ((narrow_f32(__sig_0.get()) > Math.fround(1.0 + 0.00000010000000116860974)) ? narrow_f32(__sig_0.get()) : narrow_f32(__sig_1.get()))), [__sig_0, __sig_1]));

    const __node_10 = walk_path(root, [0, 8], "data-rsjs-bind", "10");
    __rsjs_disposers.push(bind_text(__node_10, () => format_text("{:.9}|{:.9}", "[{\"align\":0,\"alternate\":false,\"arg\":0,\"domain\":null,\"f32\":true,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":false,\"precision\":9,\"string\":false,\"width\":0,\"zero\":false},{\"text\":\"|\"},{\"align\":0,\"alternate\":false,\"arg\":1,\"domain\":null,\"f32\":true,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":false,\"precision\":9,\"string\":false,\"width\":0,\"zero\":false}]", ((narrow_f32(__sig_0.get()) > (__sig_3.get() ? 1.0000001192092896 : 0.5)) ? narrow_f32(__sig_0.get()) : narrow_f32(__sig_1.get())), (((__sig_3.get() ? Math.fround(0.10000000149011612 + 0.20000000298023224) : narrow_f32(__sig_0.get())) < narrow_f32(__sig_1.get())) ? narrow_f32(__sig_0.get()) : narrow_f32(__sig_1.get()))), [__sig_0, __sig_3, __sig_1]));

    const __node_11 = walk_path(root, [0, 9], "data-rsjs-bind", "11");
    __rsjs_disposers.push(bind_text(__node_11, () => format_text("{:+}", "[{\"align\":0,\"alternate\":false,\"arg\":0,\"domain\":null,\"f32\":false,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":true,\"precision\":null,\"string\":false,\"width\":0,\"zero\":false}]", __sig_2.get()), [__sig_2]));

    const __node_12 = walk_path(root, [0, 10], "data-rsjs-input-value", "12");
    __rsjs_disposers.push(bind_input(__node_12, "value", __sig_0, undefined, true, "f32"));

    const __node_13 = walk_path(root, [0, 11], "data-rsjs-input-value", "13");
    __rsjs_disposers.push(bind_input(__node_13, "value", __sig_2, undefined, true, "f64"));

    const __node_14 = walk_path(root, [0, 12], "data-rsjs-input-value", "14");
    __rsjs_disposers.push(bind_input(__node_14, "value", __sig_4, undefined, true, "f64"));

    __rsjs_disposers.push(bind_attr(__node_3, "data-level", "value", () => display_f32(__sig_0.get()), [__sig_0]));

    __rsjs_disposers.push(bind_attr(__node_11, "title", "value", () => format_text_attr("{:.2}", "[{\"align\":0,\"alternate\":false,\"arg\":0,\"domain\":null,\"f32\":false,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":false,\"precision\":2,\"string\":false,\"width\":0,\"zero\":false}]", (__sig_2.get() + 1.0)), [__sig_2]));

    __rsjs_disposers.push(bind_delegated_events(root, "click", new Map([["1", __handler_0]])));
    return () => dispose_all(__rsjs_disposers, "rsjs bindings");
});
