import java.nio.file.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.stream.*;

/** Runs a project's own tests: JavaScript with Node, Java ones that have a main. */
class Tests {
    record One(String name, Kit.Ran ran) {}

    static boolean run(Kit.Project p) throws Exception {
        Path t = p.dir.resolve("test");
        List<Callable<One>> jobs = new ArrayList<>();
        for (Path f : Kit.files(t, ".js")) {
            String n = f.getFileName().toString();
            if (f.getParent().equals(t) && (n.endsWith(".test.js") || n.endsWith(".smoke.js")))
                jobs.add(() -> new One("test/" + n, Kit.run(List.of(Kit.ROOT.resolve("node/bin/node").toString(), f.toString()), p.dir, p.script.contains("TZ=America/Denver") ? Map.of("TZ", "America/Denver") : Map.of(), 300)));
        }
        List<Path> java = Kit.files(t, "Test.java").stream().filter(f -> f.getParent().equals(t)).toList();
        if (!java.isEmpty()) {
            p.resources();
            p.compile();
            Path to = Files.createDirectories(p.out.resolve("test"));
            Path json = Kit.ROOT.resolve("json.jar");
            // On the computer Android's own classes are only outlines, so its
            // JSON comes from a real copy; anything else of Android's says "Stub!".
            p.javac(java, List.of("-classpath", p.out.resolve("classes") + ":" + json + ":" + Kit.JAR), to, p.out.resolve("src"));
            for (Path f : java) {
                String text = Kit.read(f), pack = Kit.in(text, "(?m)^package ([\\w.]+);"), name = f.getFileName().toString().replace(".java", "");
                if (!text.contains("static void main")) continue;
                jobs.add(() -> new One("test/" + f.getFileName(), Kit.run(List.of(Kit.java(), "-ea", "-cp", String.join(":", to.toString(), p.out.resolve("classes").toString(), json.toString(), Kit.JAR.toString()), pack == null ? name : pack + "." + name), p.dir, Map.of(), 300)));
            }
        }
        if (jobs.isEmpty()) { System.out.println("There are no tests in test/."); return true; }
        var pool = Executors.newFixedThreadPool(Math.max(1, Runtime.getRuntime().availableProcessors() - 1));
        List<One> bad = new ArrayList<>();
        for (var f : pool.invokeAll(jobs)) if (f.get().ran.code() != 0) bad.add(f.get());
        pool.shutdown();
        for (One o : bad) System.out.println(o.name + " failed:\n" + tail(o.ran.said()));
        System.out.println((jobs.size() - bad.size()) + " of " + jobs.size() + " tests passed");
        return bad.isEmpty();
    }

    static String tail(String s) { var l = s.lines().toList(); return l.subList(Math.max(0, l.size() - 25), l.size()).stream().collect(Collectors.joining("\n")); }
}
