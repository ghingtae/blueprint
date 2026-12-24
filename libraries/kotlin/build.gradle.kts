plugins { `java-gradle-plugin` }

group = "io.github.ghingtae"

tasks.compileJava {
    options.release = 17
    options.encoding = "UTF-8"
}

gradlePlugin {
    plugins.create("bcode") {
        id = "io.github.ghingtae.bcode"
        implementationClass = "bcode.BcodePlugin"
    }
}

// Gradle 은 레포를 통째로 받아 이 폴더를 빌드한다. 같은 커밋의 실행 파일을 부르도록 받은 자리를 적어 둔다.
tasks.processResources {
    val home = layout.projectDirectory.dir("../..").asFile.canonicalPath
    inputs.property("home", home)
    filteringCharset = "UTF-8"
    filesMatching("bcode-home.txt") { filter { home } }
}
