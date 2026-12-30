package forge.app;

/** One thing the person saved. */
record Note(long id, String title, String text, long changed) {
    /** Titles are optional: without one, the first words stand in. */
    String heading() {
        if (!title.isBlank()) return title.strip();
        String first = text.strip().lines().findFirst().orElse("");
        return first.length() > 40 ? first.substring(0, 40).strip() + "…" : first;
    }
}
