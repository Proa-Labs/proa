import { signal, bind_text, bind_conditional, read_signal_initials, inferred_signal, signal_initial, signal_initial_float, memo, watch_query_key, bind_attr, bind_delegated_events, walk_path, hydrate, dispose_all, display_f32, format_text, json_f32, narrow_f32, num_div } from "/rsjs-runtime.js";
import { rsjs, dispose_query, register_query, rebind_query } from "/rsjs-runtime-query.js";

hydrate("livefloatkeysnapshot_fba8ffb2", (root, __rsjs_disposers = []) => {
    const __rsjs_signal_initials = read_signal_initials(root);
    const __sig_0 = signal(signal_initial_float(__rsjs_signal_initials, 0, null, true), Math.fround);
    const __sig_1 = inferred_signal(root, 1, null);
    const __sig_2 = memo(() => ((narrow_f32(__sig_0.get()) > 0.0) ? Math.fround(narrow_f32(__sig_0.get()) * 2.0) : narrow_f32(__sig_1.get())), [__sig_0, __sig_1]);
    __rsjs_disposers.push(__sig_2._dispose);
    const __sig_3 = signal(signal_initial(__rsjs_signal_initials, 3, null));
    const __sig_4 = signal(signal_initial_float(__rsjs_signal_initials, 4, 0.0));
    const __sig_5 = signal(signal_initial(__rsjs_signal_initials, 5, null));
    const __sig_6 = signal(signal_initial_float(__rsjs_signal_initials, 6, 1.0));
    const __sig_7 = inferred_signal(root, 7, null);
    const __sig_8 = inferred_signal(root, 8, null);
    const __rsjs_query_registration_0 = () => ({
        island: "livefloatkeysnapshot_fba8ffb2",
        query_id: 0,
        root,
        live_key: true,
        key: ["current", json_f32(__sig_0.get())],
        fetcher: "/api/current",
        options: { interval_ms: null, refetch_on_focus: false, download_progress: false, stream_text: false, retry_count: 0, stale_time_ms: 0 },
    });
    const __rsjs_query_0 = register_query(__rsjs_query_registration_0());
    __rsjs_disposers.push(() => dispose_query(__rsjs_query_0));
    const __rsjs_query_key_watcher_0 = watch_query_key(() => {
        rebind_query(__rsjs_query_0, __rsjs_query_registration_0());
    }, [__sig_0], __rsjs_query_0);
    __rsjs_disposers.push(__rsjs_query_key_watcher_0);
    const __rsjs_query_registration_1 = () => ({
        island: "livefloatkeysnapshot_fba8ffb2",
        query_id: 1,
        root,
        live_key: true,
        key: ["other", json_f32(__sig_2.get())],
        fetcher: "/api/other",
        options: { interval_ms: null, refetch_on_focus: false, download_progress: false, stream_text: false, retry_count: 0, stale_time_ms: 0 },
    });
    const __rsjs_query_1 = register_query(__rsjs_query_registration_1());
    __rsjs_disposers.push(() => dispose_query(__rsjs_query_1));
    const __rsjs_query_key_watcher_1 = watch_query_key(() => {
        rebind_query(__rsjs_query_1, __rsjs_query_registration_1());
    }, [__sig_2], __rsjs_query_1);
    __rsjs_disposers.push(__rsjs_query_key_watcher_1);
    const __rsjs_query_registration_2 = () => ({
        island: "livefloatkeysnapshot_fba8ffb2",
        query_id: 2,
        root,
        live_key: true,
        key: ["price", json_f32(__sig_0.get())],
        fetcher: "/api/price",
        options: { interval_ms: null, refetch_on_focus: false, download_progress: false, stream_text: false, retry_count: 0, stale_time_ms: 0 },
    });
    const __rsjs_query_2 = register_query(__rsjs_query_registration_2());
    __rsjs_disposers.push(() => dispose_query(__rsjs_query_2));
    const __rsjs_query_key_watcher_2 = watch_query_key(() => {
        rebind_query(__rsjs_query_2, __rsjs_query_registration_2());
    }, [__sig_0], __rsjs_query_2);
    __rsjs_disposers.push(__rsjs_query_key_watcher_2);
    const __rsjs_query_registration_3 = () => ({
        island: "livefloatkeysnapshot_fba8ffb2",
        query_id: 3,
        root,
        live_key: true,
        key: ["prices", json_f32(__sig_0.get())],
        fetcher: "/api/prices",
        options: { interval_ms: null, refetch_on_focus: false, download_progress: false, stream_text: false, retry_count: 0, stale_time_ms: 0 },
    });
    const __rsjs_query_3 = register_query(__rsjs_query_registration_3());
    __rsjs_disposers.push(() => dispose_query(__rsjs_query_3));
    const __rsjs_query_key_watcher_3 = watch_query_key(() => {
        rebind_query(__rsjs_query_3, __rsjs_query_registration_3());
    }, [__sig_0], __rsjs_query_3);
    __rsjs_disposers.push(__rsjs_query_key_watcher_3);

    function __handler_0(event) {
        __sig_3.set(json_f32(((narrow_f32(__sig_3.get()) === narrow_f32(__sig_0.get())) ? null : narrow_f32(__sig_0.get()))));
        __sig_4.set(num_div(narrow_f32(__sig_0.get()), 3.0));
        __sig_6.set(2.0);
        __sig_7.set(325377.125);
        try { window.localStorage?.setItem?.(String("local"), String(__sig_7._display_f32?.() ?? __sig_7.get())); } catch (_) {}
        document.dispatchEvent(new CustomEvent(String("level:changed"), { detail: json_f32(__sig_0.get()) }));
    }

    const __node_1 = walk_path(root, [0, 0], "data-rsjs-bind", "1");
    __rsjs_disposers.push(bind_text(__node_1, () => rsjs.__as_str(__rsjs_query_0.data()), [], [__rsjs_query_0]));

    const __node_2 = walk_path(root, [0, 1], "data-rsjs-bind", "2");
    __rsjs_disposers.push(bind_text(__node_2, () => rsjs.__as_str(__rsjs_query_1.data()), [], [__rsjs_query_1]));

    const __node_4 = walk_path(root, [0, 3], "data-rsjs-bind", "4");
    __rsjs_disposers.push(bind_text(__node_4, () => __sig_3.get(), [__sig_3], [], "rust-f32"));

    const __node_5 = walk_path(root, [0, 4], "data-rsjs-bind", "5");
    __rsjs_disposers.push(bind_text(__node_5, () => format_text("{:.13}", "[{\"align\":0,\"alternate\":false,\"arg\":0,\"domain\":null,\"f32\":false,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":false,\"precision\":13,\"string\":false,\"width\":0,\"zero\":false}]", num_div(narrow_f32(__sig_0.get()), 3.0)), [__sig_0]));

    const __node_6 = walk_path(root, [0, 5], "data-rsjs-bind", "6");
    __rsjs_disposers.push(bind_text(__node_6, () => format_text("{:.13}", "[{\"align\":0,\"alternate\":false,\"arg\":0,\"domain\":null,\"f32\":false,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":false,\"precision\":13,\"string\":false,\"width\":0,\"zero\":false}]", __sig_4.get()), [__sig_4]));

    const __node_7 = walk_path(root, [0, 6], "data-rsjs-bind", "7");
    __rsjs_disposers.push(bind_text(__node_7, () => ((narrow_f32(__sig_0.get()) > 0.0) ? narrow_f32(__sig_0.get()) : narrow_f32(__sig_1.get())), [__sig_0, __sig_1], [], "rust-f32"));

    const __node_8 = walk_path(root, [0, 7], "data-rsjs-bind", "8");
    __rsjs_disposers.push(bind_text(__node_8, () => format_text("{}", "[{\"arg\":0,\"attr_bool\":true,\"f32\":true,\"float\":true,\"string\":false}]", ((narrow_f32(__sig_0.get()) > 0.0) ? narrow_f32(__sig_1.get()) : narrow_f32(__sig_0.get()))), [__sig_0, __sig_1]));

    const __node_9 = walk_path(root, [0, 8], "data-rsjs-bind", "9");
    __rsjs_disposers.push(bind_text(__node_9, () => __sig_2.get(), [__sig_2], [], "rust-f32"));

    const __node_10 = walk_path(root, [0, 9], "data-rsjs-bind", "10");
    __rsjs_disposers.push(bind_text(__node_10, () => __rsjs_query_2.data(), [], [__rsjs_query_2], "json-float"));

    const __node_11 = walk_path(root, [0, 10], "data-rsjs-bind", "11");
    __rsjs_disposers.push(bind_text(__node_11, () => format_text("{}", "[{\"arg\":0,\"attr_bool\":true,\"float\":true,\"json\":true,\"string\":false}]", __rsjs_query_2.data()), [], [__rsjs_query_2]));

    const __node_12 = walk_path(root, [0, 11], "data-rsjs-bind", "12");
    __rsjs_disposers.push(bind_text(__node_12, () => rsjs.__project(__rsjs_query_3.data(), ["0"]), [], [__rsjs_query_3], "json-float"));

    const __node_13 = walk_path(root, [0, 12], "data-rsjs-bind", "13");
    __rsjs_disposers.push(bind_text(__node_13, () => format_text("{}", "[{\"arg\":0,\"attr_bool\":true,\"float\":true,\"json\":true,\"string\":false}]", ((narrow_f32(__sig_0.get()) > 0.0) ? __rsjs_query_2.data() : rsjs.__project(__rsjs_query_3.data(), ["0"]))), [__sig_0], [__rsjs_query_2, __rsjs_query_3]));

    const __node_14 = walk_path(root, [0, 13], "data-rsjs-bind", "14");
    __rsjs_disposers.push(bind_text(__node_14, () => rsjs.__project(__sig_5.get(), ["0"]), [__sig_5]));

    const __node_15 = walk_path(root, [0, 14], "data-rsjs-bind", "15");
    __rsjs_disposers.push(bind_text(__node_15, () => format_text("{}", "[{\"arg\":0,\"attr_bool\":false,\"float\":false,\"string\":false}]", rsjs.__project(__sig_5.get(), ["0"])), [__sig_5]));

    const __node_16 = walk_path(root, [0, 15], "data-rsjs-bind", "16");
    __rsjs_disposers.push(bind_text(__node_16, () => ((typeof window !== "undefined") ? (window.scrollY ?? 0) : 0), [], [], "rust-float"));

    const __node_17 = walk_path(root, [0, 16], "data-rsjs-bind", "17");
    __rsjs_disposers.push(bind_text(__node_17, () => format_text("{:.9}|{:.9}|{:.9}|{:.9}", "[{\"align\":0,\"alternate\":false,\"arg\":0,\"domain\":null,\"f32\":false,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":false,\"precision\":9,\"string\":false,\"width\":0,\"zero\":false},{\"text\":\"|\"},{\"align\":0,\"alternate\":false,\"arg\":1,\"domain\":null,\"f32\":false,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":false,\"precision\":9,\"string\":false,\"width\":0,\"zero\":false},{\"text\":\"|\"},{\"align\":0,\"alternate\":false,\"arg\":2,\"domain\":null,\"f32\":false,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":false,\"precision\":9,\"string\":false,\"width\":0,\"zero\":false},{\"text\":\"|\"},{\"align\":0,\"alternate\":false,\"arg\":3,\"domain\":null,\"f32\":false,\"fill\":\" \",\"float\":true,\"kind\":0,\"plus\":false,\"precision\":9,\"string\":false,\"width\":0,\"zero\":false}]", num_div(0.30000001192092896, __sig_6.get()), num_div(__sig_6.get(), 0.30000001192092896), num_div(0.0, __sig_6.get()), num_div((0.1 + 0.2), __sig_6.get())), [__sig_6]));

    const __node_18 = walk_path(root, [0, 17], "data-rsjs-bind", "18");
    __rsjs_disposers.push(bind_text(__node_18, () => __sig_7._text_f32?.() ?? __sig_7.get(), [__sig_7]));

    const __node_19 = walk_path(root, [0, 18], "data-rsjs-bind", "19");
    __rsjs_disposers.push(bind_text(__node_19, () => ((__sig_6.get() === 1.0) ? __sig_7._text_f32?.() ?? __sig_7.get() : __sig_1._text_f32?.() ?? __sig_1.get()), [__sig_6, __sig_7, __sig_1]));

    __rsjs_disposers.push(bind_attr(__node_18, "data-level", "value", () => __sig_7._display_f32?.() ?? __sig_7.get(), [__sig_7]));

    __rsjs_disposers.push(bind_attr(__node_18, "data-picked", "value", () => ((__sig_6.get() === 1.0) ? __sig_7._display_f32?.() ?? __sig_7.get() : __sig_1._display_f32?.() ?? __sig_1.get()), [__sig_6, __sig_7, __sig_1]));

    __rsjs_disposers.push(bind_attr(__node_18, "data-wide", "value", () => __sig_8._display_f32?.() ?? __sig_8.get(), [__sig_8]));

    __rsjs_disposers.push(bind_delegated_events(root, "click", new Map([["3", __handler_0]])));
    return () => dispose_all(__rsjs_disposers, "rsjs bindings");
});
