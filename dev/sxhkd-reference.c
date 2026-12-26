/* Prints how sxhkd reads a config, and what it runs for each key on stdin.
 *
 * Built by dev/record-hotkeys.py together with sxhkd's parse.c and types.c, where
 * `make_chord` is renamed, so that chords keep the key that the config names. The
 * rest replaces the X server: alt is mod1 and super is mod4. */
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "parse.h"
#include "sxhkd.h"
#include "grab.h"

xcb_connection_t *dpy;
xcb_window_t root;
xcb_key_symbols_t *symbols;
char *shell, *config_path, **extra_confs;
char config_file[MAXLEN], progress[3 * MAXLEN];
int num_extra_confs, redir_fd, mapping_count, timeout;
FILE *status_fifo;
hotkey_t *hotkeys_head, *hotkeys_tail;
bool running, grabbed, toggle_grab, reload, bell, chained, locked;
xcb_keysym_t abort_keysym;
chord_t *abort_chord;
uint16_t num_lock, caps_lock, scroll_lock;

/* Keycodes 10 to 13, in the rows of mod1 and mod4. */
static const xcb_keysym_t keys[] = {0xffe9, 0xffea, 0xffeb, 0xffec};
static xcb_setup_t setup_data = {.min_keycode = 10, .max_keycode = 13};
static xcb_keycode_t rows[16] = {[6] = 10, [7] = 11, [12] = 12, [13] = 13};

const xcb_setup_t *xcb_get_setup(xcb_connection_t *c) { (void) c; return &setup_data; }
xcb_keysym_t xcb_key_symbols_get_keysym(xcb_key_symbols_t *s, xcb_keycode_t code, int col)
{
	(void) s;
	return col == 0 ? keys[code - 10] : XCB_NO_SYMBOL;
}
xcb_get_modifier_mapping_cookie_t xcb_get_modifier_mapping(xcb_connection_t *c)
{
	(void) c;
	return (xcb_get_modifier_mapping_cookie_t) {0};
}
xcb_get_modifier_mapping_reply_t *xcb_get_modifier_mapping_reply(
	xcb_connection_t *c, xcb_get_modifier_mapping_cookie_t k, xcb_generic_error_t **e)
{
	(void) c, (void) k, (void) e;
	xcb_get_modifier_mapping_reply_t *reply = calloc(1, sizeof(*reply));
	reply->keycodes_per_modifier = 2;
	return reply;
}
xcb_keycode_t *xcb_get_modifier_mapping_keycodes(const xcb_get_modifier_mapping_reply_t *r) { (void) r; return rows; }
int xcb_get_modifier_mapping_keycodes_length(const xcb_get_modifier_mapping_reply_t *r) { (void) r; return 16; }

void grab(void) {}
void grab_chord(chord_t *chord) { (void) chord; }
void ungrab(void) {}
void put_status(char c, const char *s) { (void) c, (void) s; }
void warn(char *fmt, ...) { (void) fmt; }
void err(char *fmt, ...) { (void) fmt; exit(1); }
static bool graph(char c) { return c > ' ' && c < 127; }
char *lgraph(char *s) { while (*s && !graph(*s)) s++; return *s ? s : NULL; }
char *rgraph(char *s)
{
	char *end = NULL;
	for (; *s; s++)
		if (graph(*s)) end = s;
	return end;
}

chord_t *named_chord(xcb_keysym_t keysym, xcb_button_t button, uint16_t modfield, uint8_t event_type, bool replay, bool lock)
{
	if (keysym == XCB_NO_SYMBOL)
		return NULL;
	chord_t *chord = calloc(1, sizeof(chord_t));
	*chord = (chord_t) {.keysym = keysym, .button = button, .modfield = modfield,
		.event_type = event_type, .replay_event = replay, .lock_chain = lock};
	return chord;
}

int main(int argc, char *argv[])
{
	if (argc != 2)
		return 2;
	get_standard_keysyms();
	abort_chord = named_chord(ESCAPE_KEYSYM, XCB_NONE, 0, XCB_KEY_PRESS, false, false);
	load_config(argv[1]);
	/* sxhkd also adds the shift that a symbol such as exclam needs when it grabs
	 * keys. That depends on the keyboard and is not part of this. */
	/* Per hotkey: its chords, how it takes turns with others, and its command. */
	for (hotkey_t *hk = hotkeys_head; hk; hk = hk->next) {
		for (chord_t *c = hk->chain->head; c; c = c->next)
			printf("%u,%u,%d,%d ", c->keysym, c->modfield, c->event_type == XCB_KEY_RELEASE, c->lock_chain);
		printf("| %d %d %d %s\n", hk->cycle ? hk->cycle->delay : 0, hk->cycle ? hk->cycle->period : 0, hk->sync, hk->command);
	}
	puts("=");
	unsigned keysym, modfield, release;
	while (scanf("%u,%u,%u", &keysym, &modfield, &release) == 3) {
		hotkey_t *hk = find_hotkey(keysym, XCB_NONE, modfield, release ? XCB_KEY_RELEASE : XCB_KEY_PRESS, NULL);
		int index = -1;
		for (hotkey_t *h = hk; h; h = h->prev)
			index++;
		printf("%d,%d,%d\n", index, chained, locked);
	}
	return 0;
}
