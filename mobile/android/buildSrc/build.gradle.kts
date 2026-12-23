plugins {
    java
}

repositories {
    if (System.getenv("GITHUB_ACTIONS") == "true") {
        maven("https://maven-central.storage-download.googleapis.com/maven2/")
    }
    mavenCentral()
}

java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

dependencies {
    implementation("org.tomlj:tomlj:1.1.1")
    testImplementation("junit:junit:4.13.2")
}
