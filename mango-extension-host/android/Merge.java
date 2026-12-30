import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.jar.JarFile;
import java.util.stream.Stream;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.commons.ClassRemapper;
import org.objectweb.asm.commons.Remapper;
import org.objectweb.asm.tree.ClassNode;
import org.objectweb.asm.tree.FieldNode;
import org.objectweb.asm.tree.MethodNode;

/**
 * Finishes classes of the runtime at build time: Merge RUNTIME_JAR PATCH_CLASSES OUT.
 *
 * A class patch.x.Y is merged into the runtime's x.Y, and the result goes to OUT, for the host's own
 * jar, which comes first on the class path. In a patch:
 * - a method takes the place of the one with the same name and arguments, or is added;
 * - a field the runtime's class has too is that field, any other is added, and starts as 0 or null: constructors are
 *   not merged, so a patch may not give a field a value;
 * - there is no lambda and no switch over an enum: the compiler makes extra members and classes of them;
 * - a native method stands for one the runtime's class has. Named was$X, it is what X was before the patch.
 */
public class Merge {
    private static final String PATCH = "patch/";
    private static final String WAS = "was$";

    public static void main(String[] args) throws Exception {
        Path patches = Path.of(args[1]), out = Path.of(args[2]);
        List<Path> files;
        try (Stream<Path> found = Files.walk(patches.resolve(PATCH))) {
            files = found.filter(p -> p.toString().endsWith(".class")).toList();
        }
        try (JarFile runtime = new JarFile(args[0])) {
            for (Path file : files) {
                ClassNode patch = new ClassNode();
                new ClassReader(Files.readAllBytes(file)).accept(new ClassRemapper(patch, new Remapper(Opcodes.ASM9) {
                    @Override
                    public String map(String name) {
                        return name.startsWith(PATCH) ? name.substring(PATCH.length()) : name;
                    }
                }), 0);
                // One with a $ in its name is fine when it is written that way, for a class inside another of the runtime's.
                if (patch.nestHostClass != null) throw new IllegalStateException(file + ": a patch has no classes of its own");
                ClassNode target = new ClassNode();
                try (InputStream in = runtime.getInputStream(runtime.getEntry(patch.name + ".class"))) {
                    new ClassReader(in).accept(target, 0);
                }
                merge(patch, target);
                ClassWriter written = new ClassWriter(0);
                target.accept(written);
                Path to = out.resolve(patch.name + ".class");
                Files.createDirectories(to.getParent());
                Files.write(to, written.toByteArray());
            }
        }
        System.out.println(files.size() + " classes of the runtime finished");
    }

    private static void merge(ClassNode patch, ClassNode target) {
        for (MethodNode method : patch.methods) {
            if ((method.access & Opcodes.ACC_NATIVE) == 0) continue;
            boolean was = method.name.startsWith(WAS);
            MethodNode there = find(target, was ? method.name.substring(WAS.length()) : method.name, method.desc);
            if (there == null) throw new IllegalStateException(target.name + " has no " + method.name + method.desc);
            if (was) there.name = method.name;
        }
        for (MethodNode method : patch.methods) {
            if ((method.access & Opcodes.ACC_NATIVE) != 0 || method.name.equals("<init>")) continue;
            if (method.name.equals("<clinit>")) throw new IllegalStateException(target.name + ": a patch has no static fields with values");
            target.methods.remove(find(target, method.name, method.desc));
            target.methods.add(method);
        }
        for (FieldNode field : patch.fields) {
            if (target.fields.stream().noneMatch(f -> f.name.equals(field.name) && f.desc.equals(field.desc))) target.fields.add(field);
        }
        target.version = Math.max(target.version, patch.version);
    }

    private static MethodNode find(ClassNode in, String name, String desc) {
        return in.methods.stream().filter(m -> m.name.equals(name) && m.desc.equals(desc)).findFirst().orElse(null);
    }
}
