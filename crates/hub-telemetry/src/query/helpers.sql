CREATE TEMP MACRO get_bool(items, k) AS list_filter(items, lambda a: a.name = k)[1].bool_value;
CREATE TEMP MACRO get_int(items, k) AS list_filter(items, lambda a: a.name = k)[1].int_value;
CREATE TEMP MACRO get_double(items, k) AS list_filter(items, lambda a: a.name = k)[1].double_value;
CREATE TEMP MACRO get_text(items, k) AS list_filter(items, lambda a: a.name = k)[1].label;
