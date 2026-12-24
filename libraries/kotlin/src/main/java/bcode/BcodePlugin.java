package bcode;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import org.gradle.api.Plugin;
import org.gradle.api.Project;
import org.gradle.api.tasks.Exec;

public class BcodePlugin implements Plugin<Project> {
    @Override
    public void apply(Project project) {
        Project root = project.getRootProject();
        String name = File.separatorChar == '\\' ? "bin/bcode.exe" : "bin/bcode";
        String bcode = new File(home(), name).getPath();
        var check = root.getTasks().register("bcodeCheck", Exec.class, task -> {
            task.setDescription("구조를 검사한다");
            task.setGroup("verification");
            task.setWorkingDir(root.getRootDir());
            task.commandLine(bcode, "check");
        });
        // compileKotlin, compileDebugKotlin, compileJava 처럼 컴파일하는 작업만 막는다. clean 과 IDE 의 동기화는 위반이 있어도 된다.
        root.allprojects(module -> module.getTasks()
                .matching(task -> task.getName().startsWith("compile"))
                .configureEach(task -> task.dependsOn(check)));
    }

    private static String home() {
        try (InputStream file = BcodePlugin.class.getResourceAsStream("/bcode-home.txt")) {
            return new String(file.readAllBytes(), StandardCharsets.UTF_8).strip();
        } catch (IOException error) {
            throw new UncheckedIOException(error);
        }
    }
}
